//! Conecta la interfaz (Slint) con el núcleo (monquin-core).
//!
//! Las consultas a PostgreSQL local tardan milisegundos, así que se ejecutan
//! de forma directa (`block_on`) y la interfaz se actualiza al instante.
//!
//! Los permisos se comprueban aquí además de ocultar botones en la interfaz:
//! un empleado no puede anular, editar productos, ver informes ni cambiar
//! usuarios o ajustes.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use monquin_core::escpos::{self, Codificacion, OpcionesEscPos};
use monquin_core::impresion::{self, OpcionesTicket};
use monquin_core::informes::{self, Periodo};
use monquin_core::modelos::{DatosProducto, LineaVenta, Producto, Rol, TicketDetalle, Usuario};
use monquin_core::{dinero, productos, usuarios, ventas, PgPool};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::Runtime;

use crate::config::{Config, Destino, Impresion};
use crate::{
    exportar, impresora, AjustesUI, AppWindow, BarraUI, FilaInformeUI, LineaCarritoUI, ProductoUI, TicketUI,
    Tienda, UsuarioUI,
};

const LIMITE_BUSQUEDA: i64 = 80;
const LIMITE_INVENTARIO: i64 = 5000;
const LIMITE_TICKETS: i64 = 300;
const LIMITE_INFORME: i64 = 10;
/// Tras tantos PIN incorrectos seguidos hay que esperar un poco.
const FALLOS_MAX: u32 = 5;
const ESPERA_FALLOS: Duration = Duration::from_secs(30);

struct ItemCarrito {
    producto: Producto,
    cantidad: i32,
}

struct Ctx {
    rt: Rc<Runtime>,
    pool: PgPool,
    config: RefCell<Config>,
    ui: Weak<AppWindow>,
    carrito: RefCell<Vec<ItemCarrito>>,
    filtro_inventario: RefCell<String>,
    aviso_id: Rc<Cell<u64>>,
    usuario: RefCell<Option<Usuario>>,
    fallos: Cell<u32>,
    bloqueado_hasta: Cell<Option<Instant>>,
    /// Impresoras de Windows tal como se listan en Ajustes (índice 2 en adelante).
    impresoras: RefCell<Vec<String>>,
}

/// Logo o icono propio del negocio, si lo ha puesto en C:\ProgramData\MONQUIN\marca.
pub fn imagen_propia(archivo: &str) -> Option<slint::Image> {
    slint::Image::load_from_path(&monquin_core::config::marca_propia(archivo)?).ok()
}

/// Crea la ventana principal con todos sus datos y acciones conectados.
pub fn crear(rt: Rc<Runtime>, pool: PgPool, config: Config) -> Result<AppWindow, slint::PlatformError> {
    let ui = AppWindow::new()?;
    let ctx = Rc::new(Ctx {
        rt,
        pool,
        config: RefCell::new(config),
        ui: ui.as_weak(),
        carrito: RefCell::new(Vec::new()),
        filtro_inventario: RefCell::new(String::new()),
        aviso_id: Rc::new(Cell::new(0)),
        usuario: RefCell::new(None),
        fallos: Cell::new(0),
        bloqueado_hasta: Cell::new(None),
        impresoras: RefCell::new(Vec::new()),
    });
    let t = ui.global::<Tienda>();
    if let Some(img) = imagen_propia("logo.png") {
        t.set_logo(img);
    }
    if let Some(img) = imagen_propia("icono.png") {
        t.set_icono(img);
    }

    // --- Sesión ---
    let c = ctx.clone();
    t.on_iniciar_sesion(move |id, pin| c.iniciar_sesion(id as i64, &pin));
    let c = ctx.clone();
    t.on_crear_primer_admin(move |nombre, pin, pin2| c.crear_primer_admin(&nombre, &pin, &pin2));
    let c = ctx.clone();
    t.on_cerrar_sesion(move || c.cerrar_sesion());
    let c = ctx.clone();
    t.on_recuperar_pin(move |id, codigo, pin, pin2| c.recuperar_pin(id as i64, &codigo, &pin, &pin2));
    let c = ctx.clone();
    t.on_generar_codigo_recuperacion(move || {
        if c.exigir_admin() {
            c.nuevo_codigo_recuperacion();
        }
    });

    // --- Venta ---
    let c = ctx.clone();
    t.on_buscar(move |texto| c.buscar(&texto));
    let c = ctx.clone();
    t.on_agregar_por_codigo(move |texto| c.agregar_por_codigo(&texto));
    let c = ctx.clone();
    t.on_agregar(move |id| c.agregar_por_id(id as i64));
    let c = ctx.clone();
    t.on_cambiar_cantidad(move |indice, delta| c.cambiar_cantidad(indice as usize, delta));
    let c = ctx.clone();
    t.on_quitar(move |indice| c.quitar(indice as usize));
    let c = ctx.clone();
    t.on_vaciar_carrito(move || {
        c.carrito.borrow_mut().clear();
        c.refrescar_carrito();
    });
    let c = ctx.clone();
    t.on_cobrar(move || c.cobrar());

    // --- Inventario ---
    let c = ctx.clone();
    t.on_filtrar_inventario(move |texto| {
        *c.filtro_inventario.borrow_mut() = texto.to_string();
        c.refrescar_inventario();
    });
    let c = ctx.clone();
    t.on_guardar_producto(move |id, codigo, nombre, precio, stock| {
        c.guardar_producto(id as i64, &codigo, &nombre, &precio, &stock)
    });
    let c = ctx.clone();
    t.on_entrada_stock(move |id, cantidad| c.entrada_stock(id as i64, &cantidad));
    let c = ctx.clone();
    t.on_desactivar_producto(move |id| c.desactivar(id as i64));

    // --- Tickets ---
    let c = ctx.clone();
    t.on_cargar_tickets(move || c.refrescar_tickets());
    let c = ctx.clone();
    t.on_ver_ticket(move |id| c.ver_ticket(id as i64));
    let c = ctx.clone();
    t.on_anular_ticket(move |id| c.anular_ticket(id as i64));
    let c = ctx.clone();
    t.on_imprimir_ticket(move |id| c.imprimir_ticket(id as i64));

    // --- Informes ---
    let c = ctx.clone();
    t.on_cargar_informes(move |periodo| c.cargar_informes(periodo));
    let c = ctx.clone();
    t.on_exportar_excel(move || c.exportar_excel());

    // --- Usuarios ---
    let c = ctx.clone();
    t.on_cargar_usuarios(move || c.refrescar_usuarios());
    let c = ctx.clone();
    t.on_guardar_usuario(move |id, nombre, admin, pin, pin2| c.guardar_usuario(id as i64, &nombre, admin, &pin, &pin2));
    let c = ctx.clone();
    t.on_desactivar_usuario(move |id| c.desactivar_usuario(id as i64));

    // --- Ajustes ---
    let c = ctx.clone();
    t.on_cargar_ajustes(move || c.cargar_ajustes());
    let c = ctx.clone();
    t.on_guardar_ajustes(move |a| c.guardar_ajustes(&a));
    let c = ctx.clone();
    t.on_probar_impresora(move |a| c.probar_impresora(&a));
    let c = ctx.clone();
    t.on_abrir_cajon(move |a| c.abrir_cajon(&a));

    // Estado inicial: pantalla de acceso.
    ctx.refrescar_usuarios();
    ctx.buscar("");
    ctx.refrescar_carrito();
    ctx.refrescar_resumen();

    Ok(ui)
}

impl Ctx {
    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("la ventana principal ya no existe")
    }

    fn esperar<F: Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }

    fn dinero(&self, centimos: i64) -> SharedString {
        format!("{} {}", self.config.borrow().moneda, dinero::formatear(centimos)).into()
    }

    /// Muestra un aviso flotante que desaparece solo.
    fn aviso(&self, texto: impl Into<String>, es_error: bool) {
        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_mensaje(texto.into().into());
        t.set_mensaje_es_error(es_error);

        let id = self.aviso_id.get() + 1;
        self.aviso_id.set(id);
        let actual = self.aviso_id.clone();
        let ui_debil = self.ui.clone();
        let duracion = Duration::from_millis(if es_error { 4500 } else { 2500 });
        slint::Timer::single_shot(duracion, move || {
            if actual.get() == id {
                if let Some(ui) = ui_debil.upgrade() {
                    ui.global::<Tienda>().set_mensaje(SharedString::new());
                }
            }
        });
    }

    fn error(&self, e: impl std::fmt::Display) {
        self.aviso(e.to_string(), true);
    }

    fn producto_ui(&self, p: &Producto) -> ProductoUI {
        ProductoUI {
            id: p.id as i32,
            codigo: p.codigo.as_str().into(),
            nombre: p.nombre.as_str().into(),
            precio: self.dinero(p.precio_centimos),
            precio_edit: dinero::formatear(p.precio_centimos).into(),
            stock: p.stock,
        }
    }

    // ------------------------------------------------------------ Sesión

    fn uid(&self) -> Option<i64> {
        self.usuario.borrow().as_ref().map(|u| u.id)
    }

    fn es_admin(&self) -> bool {
        self.usuario.borrow().as_ref().is_some_and(Usuario::es_admin)
    }

    /// Comprueba que hay alguien dentro.
    fn exigir_sesion(&self) -> bool {
        if self.usuario.borrow().is_none() {
            self.aviso("Entra con tu usuario primero", true);
            return false;
        }
        true
    }

    /// Comprueba que el usuario es administrador.
    fn exigir_admin(&self) -> bool {
        if !self.es_admin() {
            self.aviso("Solo un administrador puede hacer esto", true);
            return false;
        }
        true
    }

    /// Si hay espera por intentos fallidos, avisa y devuelve true.
    fn bloqueado(&self) -> bool {
        if let Some(hasta) = self.bloqueado_hasta.get() {
            let ahora = Instant::now();
            if ahora < hasta {
                let s = (hasta - ahora).as_secs() + 1;
                self.aviso(format!("Demasiados intentos. Espera {s} segundos."), true);
                return true;
            }
            self.bloqueado_hasta.set(None);
        }
        false
    }

    /// Cuenta un intento fallido (PIN o código) y bloquea tras varios seguidos.
    fn fallo(&self, que: &str) {
        let fallos = self.fallos.get() + 1;
        self.fallos.set(fallos);
        if fallos >= FALLOS_MAX {
            self.fallos.set(0);
            self.bloqueado_hasta.set(Some(Instant::now() + ESPERA_FALLOS));
            self.aviso(format!("{que} incorrecto. Demasiados intentos: espera 30 segundos."), true);
        } else {
            self.aviso(format!("{que} incorrecto"), true);
        }
    }

    fn iniciar_sesion(&self, id: i64, pin: &str) -> bool {
        if self.bloqueado() {
            return false;
        }
        match self.esperar(usuarios::iniciar_sesion(&self.pool, id, pin.trim())) {
            Ok(Some(u)) => {
                self.fallos.set(0);
                self.abrir_sesion(u);
                true
            }
            Ok(None) => {
                self.fallo("PIN");
                false
            }
            Err(e) => {
                self.error(e);
                self.refrescar_usuarios();
                false
            }
        }
    }

    fn crear_primer_admin(&self, nombre: &str, pin: &str, pin2: &str) -> bool {
        if pin != pin2 {
            self.aviso("Los dos PIN no coinciden", true);
            return false;
        }
        match self.esperar(usuarios::hay_usuarios(&self.pool)) {
            Ok(true) => {
                // Alguien lo creó desde otro PC mientras tanto.
                self.refrescar_usuarios();
                self.aviso("Ya hay usuarios: elige el tuyo", true);
                return false;
            }
            Ok(false) => {}
            Err(e) => {
                self.error(e);
                return false;
            }
        }
        match self.esperar(usuarios::crear(&self.pool, nombre, pin.trim(), Rol::Admin)) {
            Ok(u) => {
                self.refrescar_usuarios();
                self.abrir_sesion(u);
                // Desde el primer momento hay forma de recuperar el PIN.
                self.nuevo_codigo_recuperacion();
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// «¿Olvidaste tu PIN?»: PIN nuevo para un administrador con el código.
    fn recuperar_pin(&self, id: i64, codigo: &str, pin: &str, pin2: &str) -> bool {
        if self.bloqueado() {
            return false;
        }
        let (pin, pin2) = (pin.trim(), pin2.trim());
        if pin != pin2 {
            self.aviso("Los dos PIN no coinciden", true);
            return false;
        }
        match self.esperar(usuarios::recuperar_pin(&self.pool, id, codigo, pin)) {
            Ok(Some(u)) => {
                self.fallos.set(0);
                self.abrir_sesion(u);
                self.aviso("PIN cambiado. Apunta el código nuevo.", false);
                // El código usado ya no vale: se crea y enseña otro.
                self.nuevo_codigo_recuperacion();
                true
            }
            Ok(None) => {
                self.fallo("Código");
                false
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// Genera un código de recuperación y lo enseña una vez.
    fn nuevo_codigo_recuperacion(&self) {
        match self.esperar(usuarios::generar_codigo_recuperacion(&self.pool, self.uid())) {
            Ok(codigo) => {
                let ui = self.ui();
                let t = ui.global::<Tienda>();
                t.set_codigo_recuperacion(codigo.into());
                t.set_mostrar_codigo(true);
                t.set_hay_codigo_recuperacion(true);
            }
            Err(e) => self.error(e),
        }
    }

    fn abrir_sesion(&self, u: Usuario) {
        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_usuario_nombre(u.nombre.as_str().into());
        t.set_es_admin(u.es_admin());
        t.set_usuario_id(u.id as i32);
        self.aviso(format!("Hola, {}", u.nombre), false);
        *self.usuario.borrow_mut() = Some(u);
        self.refrescar_resumen();
        self.buscar("");
    }

    fn cerrar_sesion(&self) {
        *self.usuario.borrow_mut() = None;
        self.carrito.borrow_mut().clear();
        self.refrescar_carrito();
        let ui = self.ui();
        ui.set_pagina(0);
        let t = ui.global::<Tienda>();
        t.set_mostrar_ticket(false);
        t.set_mostrar_codigo(false);
        t.set_codigo_recuperacion(SharedString::new());
        t.set_es_admin(false);
        t.set_usuario_nombre(SharedString::new());
        t.set_usuario_id(-1);
        self.refrescar_usuarios();
    }

    // ---------------------------------------------------------- Usuarios

    fn refrescar_usuarios(&self) {
        let lista = match self.esperar(usuarios::listar(&self.pool)) {
            Ok(l) => l,
            Err(e) => return self.error(e),
        };
        let filas: Vec<UsuarioUI> = lista
            .iter()
            .map(|u| UsuarioUI {
                id: u.id as i32,
                nombre: u.nombre.as_str().into(),
                inicial: u.nombre.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default().into(),
                admin: u.es_admin(),
                rol: u.rol.nombre().into(),
            })
            .collect();
        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_hay_usuarios(!filas.is_empty());
        if let Ok(hay) = self.esperar(usuarios::hay_codigo_recuperacion(&self.pool)) {
            t.set_hay_codigo_recuperacion(hay);
        }
        t.set_usuarios(ModelRc::new(VecModel::from(filas)));
    }

    fn guardar_usuario(&self, id: i64, nombre: &str, admin: bool, pin: &str, pin2: &str) -> bool {
        if !self.exigir_admin() {
            return false;
        }
        let (pin, pin2) = (pin.trim(), pin2.trim());
        if pin != pin2 {
            self.aviso("Los dos PIN no coinciden", true);
            return false;
        }
        let rol = if admin { Rol::Admin } else { Rol::Empleado };
        let resultado = if id < 0 {
            if pin.is_empty() {
                self.aviso("Escribe un PIN para el nuevo usuario", true);
                return false;
            }
            self.esperar(usuarios::crear(&self.pool, nombre, pin, rol))
        } else {
            let pin = (!pin.is_empty()).then_some(pin);
            self.esperar(usuarios::actualizar(&self.pool, id, nombre, rol, pin))
        };
        match resultado {
            Ok(u) => {
                self.aviso(format!("Guardado «{}»", u.nombre), false);
                // Si me he cambiado a mí mismo, actualiza la sesión.
                if Some(u.id) == self.uid() {
                    let ui = self.ui();
                    let t = ui.global::<Tienda>();
                    t.set_usuario_nombre(u.nombre.as_str().into());
                    t.set_es_admin(u.es_admin());
                    if !u.es_admin() {
                        ui.set_pagina(0);
                    }
                    *self.usuario.borrow_mut() = Some(u);
                }
                self.refrescar_usuarios();
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    fn desactivar_usuario(&self, id: i64) {
        if !self.exigir_admin() {
            return;
        }
        if Some(id) == self.uid() {
            return self.aviso("No puedes darte de baja a ti mismo", true);
        }
        match self.esperar(usuarios::desactivar(&self.pool, id)) {
            Ok(()) => {
                self.aviso("Usuario dado de baja", false);
                self.refrescar_usuarios();
            }
            Err(e) => self.error(e),
        }
    }

    // ------------------------------------------------------------- Venta

    fn buscar(&self, texto: &str) {
        match self.esperar(productos::buscar(&self.pool, texto, LIMITE_BUSQUEDA)) {
            Ok(lista) => {
                let filas: Vec<ProductoUI> = lista.iter().map(|p| self.producto_ui(p)).collect();
                self.ui().global::<Tienda>().set_resultados(ModelRc::new(VecModel::from(filas)));
            }
            Err(e) => self.error(e),
        }
    }

    /// Enter en el buscador: código exacto (lector de barras) o único resultado.
    fn agregar_por_codigo(&self, texto: &str) {
        let texto = texto.trim();
        if texto.is_empty() {
            return;
        }
        match self.esperar(productos::por_codigo(&self.pool, texto)) {
            Ok(Some(p)) => self.agregar_producto(p),
            Ok(None) => match self.esperar(productos::buscar(&self.pool, texto, 2)) {
                Ok(mut lista) if lista.len() == 1 => self.agregar_producto(lista.remove(0)),
                Ok(lista) if lista.is_empty() => {
                    self.aviso(format!("No existe ningún producto «{texto}»"), true)
                }
                Ok(_) => self.aviso("Hay varios resultados: elige uno de la lista", true),
                Err(e) => self.error(e),
            },
            Err(e) => self.error(e),
        }
    }

    fn agregar_por_id(&self, id: i64) {
        match self.esperar(productos::por_id(&self.pool, id)) {
            Ok(p) => self.agregar_producto(p),
            Err(e) => self.error(e),
        }
    }

    fn agregar_producto(&self, p: Producto) {
        {
            let mut carrito = self.carrito.borrow_mut();
            let en_carrito = carrito
                .iter()
                .find(|i| i.producto.id == p.id)
                .map_or(0, |i| i.cantidad);
            if en_carrito + 1 > p.stock {
                drop(carrito);
                self.aviso(format!("Sin stock de «{}» (disponible: {})", p.nombre, p.stock), true);
                return;
            }
            match carrito.iter_mut().find(|i| i.producto.id == p.id) {
                Some(item) => {
                    item.cantidad += 1;
                    item.producto = p;
                }
                None => carrito.push(ItemCarrito { producto: p, cantidad: 1 }),
            }
        }
        self.refrescar_carrito();
    }

    fn cambiar_cantidad(&self, indice: usize, delta: i32) {
        {
            let mut carrito = self.carrito.borrow_mut();
            let Some(item) = carrito.get_mut(indice) else { return };
            let nueva = item.cantidad + delta;
            if delta > 0 && nueva > item.producto.stock {
                let msg = format!(
                    "Sin stock de «{}» (disponible: {})",
                    item.producto.nombre, item.producto.stock
                );
                drop(carrito);
                self.aviso(msg, true);
                return;
            }
            if nueva <= 0 {
                carrito.remove(indice);
            } else {
                item.cantidad = nueva;
            }
        }
        self.refrescar_carrito();
    }

    fn quitar(&self, indice: usize) {
        {
            let mut carrito = self.carrito.borrow_mut();
            if indice < carrito.len() {
                carrito.remove(indice);
            }
        }
        self.refrescar_carrito();
    }

    fn refrescar_carrito(&self) {
        let carrito = self.carrito.borrow();
        let mut total = 0i64;
        let mut articulos = 0i32;
        let lineas: Vec<LineaCarritoUI> = carrito
            .iter()
            .map(|i| {
                let subtotal = i.producto.precio_centimos * i.cantidad as i64;
                total += subtotal;
                articulos += i.cantidad;
                LineaCarritoUI {
                    producto_id: i.producto.id as i32,
                    nombre: i.producto.nombre.as_str().into(),
                    cantidad: i.cantidad,
                    precio: self.dinero(i.producto.precio_centimos),
                    subtotal: self.dinero(subtotal),
                }
            })
            .collect();
        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_carrito(ModelRc::new(VecModel::from(lineas)));
        t.set_total(self.dinero(total));
        t.set_articulos(articulos);
    }

    fn cobrar(&self) {
        if !self.exigir_sesion() {
            return;
        }
        let lineas: Vec<LineaVenta> = self
            .carrito
            .borrow()
            .iter()
            .map(|i| LineaVenta { producto_id: i.producto.id, cantidad: i.cantidad })
            .collect();
        if lineas.is_empty() {
            return;
        }
        match self.esperar(ventas::registrar_venta(&self.pool, &lineas, "pc", self.uid())) {
            Ok(detalle) => {
                self.carrito.borrow_mut().clear();
                self.refrescar_carrito();
                self.buscar("");
                self.refrescar_resumen();
                self.mostrar_ticket(&detalle);
                let numero = impresion::numero_ticket(detalle.ticket.id);
                let i = self.config.borrow().impresion.clone();
                let cajon = i.termica && i.abrir_cajon;
                if i.imprimir_al_cobrar {
                    // El aviso de la impresión sustituye al de la venta.
                    self.imprimir_detalle(&detalle, cajon);
                } else {
                    if cajon {
                        self.enviar_termica(&i, &escpos::abrir_cajon(), "cajon");
                    }
                    self.aviso(format!("Venta registrada · Ticket Nº {numero}"), false);
                }
            }
            Err(e) => self.error(e),
        }
    }

    fn refrescar_resumen(&self) {
        match self.esperar(ventas::resumen_hoy(&self.pool)) {
            Ok(r) => {
                let ui = self.ui();
                let t = ui.global::<Tienda>();
                t.set_ventas_hoy(self.dinero(r.total_centimos));
                t.set_tickets_hoy(r.tickets as i32);
            }
            Err(e) => self.error(e),
        }
    }

    // -------------------------------------------------------- Inventario

    fn refrescar_inventario(&self) {
        let filtro = self.filtro_inventario.borrow().clone();
        match self.esperar(productos::buscar(&self.pool, &filtro, LIMITE_INVENTARIO)) {
            Ok(lista) => {
                let filas: Vec<ProductoUI> = lista.iter().map(|p| self.producto_ui(p)).collect();
                self.ui().global::<Tienda>().set_productos(ModelRc::new(VecModel::from(filas)));
            }
            Err(e) => self.error(e),
        }
    }

    fn guardar_producto(&self, id: i64, codigo: &str, nombre: &str, precio: &str, stock: &str) -> bool {
        if !self.exigir_admin() {
            return false;
        }
        let precio_centimos = match dinero::parsear(precio) {
            Ok(v) => v,
            Err(e) => {
                self.aviso(e, true);
                return false;
            }
        };
        let stock = stock.trim();
        let stock: i32 = if stock.is_empty() {
            0
        } else {
            match stock.parse() {
                Ok(v) => v,
                Err(_) => {
                    self.aviso("El stock debe ser un número entero", true);
                    return false;
                }
            }
        };
        let datos = DatosProducto {
            codigo: codigo.to_string(),
            nombre: nombre.to_string(),
            precio_centimos,
            stock,
        };
        let resultado = if id < 0 {
            self.esperar(productos::crear(&self.pool, &datos, self.uid()))
        } else {
            self.esperar(productos::actualizar(&self.pool, id, &datos, self.uid()))
        };
        match resultado {
            Ok(p) => {
                self.aviso(format!("Guardado «{}»", p.nombre), false);
                self.refrescar_tras_cambio_producto();
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    fn entrada_stock(&self, id: i64, cantidad: &str) -> bool {
        if !self.exigir_sesion() {
            return false;
        }
        let Ok(cantidad) = cantidad.trim().parse::<i32>() else {
            self.aviso("Escribe un número entero de unidades", true);
            return false;
        };
        match self.esperar(productos::entrada_stock(&self.pool, id, cantidad, self.uid())) {
            Ok(p) => {
                self.aviso(format!("+{cantidad} uds. de «{}» · stock: {}", p.nombre, p.stock), false);
                self.refrescar_tras_cambio_producto();
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    fn desactivar(&self, id: i64) {
        if !self.exigir_admin() {
            return;
        }
        match self.esperar(productos::desactivar(&self.pool, id)) {
            Ok(()) => {
                self.carrito.borrow_mut().retain(|i| i.producto.id != id);
                self.refrescar_carrito();
                self.aviso("Producto dado de baja", false);
                self.refrescar_tras_cambio_producto();
            }
            Err(e) => self.error(e),
        }
    }

    fn refrescar_tras_cambio_producto(&self) {
        self.refrescar_inventario();
        self.buscar("");
    }

    // ----------------------------------------------------------- Tickets

    fn refrescar_tickets(&self) {
        self.refrescar_resumen();
        match self.esperar(ventas::listar_tickets(&self.pool, LIMITE_TICKETS)) {
            Ok(lista) => {
                let filas: Vec<TicketUI> = lista
                    .iter()
                    .map(|t| TicketUI {
                        id: t.id as i32,
                        numero: format!("Nº {}", impresion::numero_ticket(t.id)).into(),
                        fecha: impresion::fecha_local(&t.fecha).into(),
                        total: self.dinero(t.total_centimos),
                        articulos: t.articulos as i32,
                        anulado: t.anulado,
                        vendedor: t.vendedor.as_deref().unwrap_or("—").into(),
                    })
                    .collect();
                self.ui().global::<Tienda>().set_tickets(ModelRc::new(VecModel::from(filas)));
            }
            Err(e) => self.error(e),
        }
    }

    fn texto_ticket(&self, d: &TicketDetalle) -> String {
        let c = self.config.borrow();
        impresion::texto_ticket(d, &OpcionesTicket { negocio: &c.negocio, moneda: &c.moneda, ancho: c.ancho_ticket })
    }

    fn mostrar_ticket(&self, d: &TicketDetalle) {
        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_ticket_texto(self.texto_ticket(d).into());
        t.set_ticket_id(d.ticket.id as i32);
        t.set_ticket_anulado(d.ticket.anulado);
        t.set_mostrar_ticket(true);
    }

    fn ver_ticket(&self, id: i64) {
        match self.esperar(ventas::detalle(&self.pool, id)) {
            Ok(d) => self.mostrar_ticket(&d),
            Err(e) => self.error(e),
        }
    }

    fn anular_ticket(&self, id: i64) {
        if !self.exigir_admin() {
            return;
        }
        match self.esperar(ventas::anular(&self.pool, id, self.uid())) {
            Ok(d) => {
                self.mostrar_ticket(&d);
                self.refrescar_tickets();
                self.buscar("");
                self.aviso("Ticket anulado · stock devuelto", false);
            }
            Err(e) => self.error(e),
        }
    }

    fn imprimir_ticket(&self, id: i64) {
        match self.esperar(ventas::detalle(&self.pool, id)) {
            Ok(d) => self.imprimir_detalle(&d, false),
            Err(e) => self.error(e),
        }
    }

    /// Guarda el ticket en .txt y lo imprime en la impresora configurada.
    fn imprimir_detalle(&self, d: &TicketDetalle, abrir_cajon: bool) {
        let (carpeta, impresion_cfg) = {
            let c = self.config.borrow();
            (c.carpeta_tickets.clone(), c.impresion.clone())
        };
        let nombre = format!("ticket-{}", impresion::numero_ticket(d.ticket.id));
        let ruta = carpeta.join(format!("{nombre}.txt"));
        let guardado = std::fs::create_dir_all(&carpeta).and_then(|_| std::fs::write(&ruta, self.texto_ticket(d)));
        if let Err(e) = guardado {
            return self.aviso(format!("No se pudo guardar el ticket: {e}"), true);
        }

        if impresion_cfg.termica {
            let bytes = {
                let c = self.config.borrow();
                escpos::ticket(
                    d,
                    &OpcionesTicket { negocio: &c.negocio, moneda: &c.moneda, ancho: c.ancho_ticket },
                    &OpcionesEscPos {
                        codificacion: impresion_cfg.codificacion,
                        cortar: impresion_cfg.cortar,
                        abrir_cajon,
                    },
                )
            };
            self.enviar_termica(&impresion_cfg, &bytes, &nombre);
        } else {
            imprimir_con_windows(&ruta, |msg, err| self.aviso(msg, err));
        }
    }

    fn enviar_termica(&self, i: &Impresion, bytes: &[u8], nombre: &str) {
        let carpeta = self.config.borrow().carpeta_tickets.clone();
        match impresora::enviar(&i.destino, bytes, &carpeta, nombre) {
            Ok(msg) => self.aviso(msg, false),
            Err(msg) => self.aviso(msg, true),
        }
    }

    // ---------------------------------------------------------- Informes

    fn cargar_informes(&self, indice: i32) {
        if !self.exigir_admin() {
            return;
        }
        let p = Periodo::desde_indice(indice);
        let pool = &self.pool;
        let datos = self.esperar(async {
            let desde = informes::inicio(pool, p).await?;
            Ok::<_, monquin_core::Error>((
                informes::ventas_por_periodo(pool, p).await?,
                informes::resumen(pool, desde).await?,
                informes::mas_vendidos(pool, desde, LIMITE_INFORME).await?,
                informes::sin_ventas(pool, desde, LIMITE_INFORME).await?,
                informes::por_vendedor(pool, desde).await?,
                informes::valor_inventario(pool).await?,
                informes::cambios_precio(pool, desde, LIMITE_INFORME).await?,
            ))
        });
        let (serie, r, top, sin, vend, inv, precios) = match datos {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };

        let maximo = serie.iter().map(|x| x.total_centimos).max().unwrap_or(0).max(1);
        let n = serie.len();
        let cada = n.div_ceil(12).max(1);
        let barras: Vec<BarraUI> = serie
            .iter()
            .enumerate()
            .map(|(i, x)| BarraUI {
                etiqueta: p.etiqueta(x.inicio).into(),
                valor: self.dinero(x.total_centimos),
                detalle: format!("{} ticket{}", x.tickets, if x.tickets == 1 { "" } else { "s" }).into(),
                proporcion: x.total_centimos as f32 / maximo as f32,
                // Con muchas barras se rotula una de cada «cada», contando desde hoy.
                mostrar_etiqueta: (n - 1 - i) % cada == 0,
            })
            .collect();

        let top: Vec<FilaInformeUI> = top
            .iter()
            .map(|x| FilaInformeUI {
                titulo: x.nombre.as_str().into(),
                detalle: x.codigo.as_str().into(),
                valor: format!("{} uds.", x.unidades).into(),
                extra: self.dinero(x.importe_centimos),
            })
            .collect();
        let sin: Vec<FilaInformeUI> = sin
            .iter()
            .map(|x| FilaInformeUI {
                titulo: x.nombre.as_str().into(),
                detalle: match &x.ultima_venta {
                    Some(f) => format!("Stock {} · última venta {}", x.stock, impresion::fecha_local(f).split(' ').next().unwrap_or("")),
                    None => format!("Stock {} · nunca vendido", x.stock),
                }
                .into(),
                valor: self.dinero(x.valor_centimos),
                extra: "en stock".into(),
            })
            .collect();
        let total_vendedores: i64 = vend.iter().map(|v| v.total_centimos).sum::<i64>().max(1);
        let vend: Vec<FilaInformeUI> = vend
            .iter()
            .map(|v| FilaInformeUI {
                titulo: v.nombre.as_str().into(),
                detalle: format!("{} ticket{}", v.tickets, if v.tickets == 1 { "" } else { "s" }).into(),
                valor: self.dinero(v.total_centimos),
                extra: format!("{:.0} %", v.total_centimos as f64 * 100.0 / total_vendedores as f64).into(),
            })
            .collect();

        let precios: Vec<FilaInformeUI> = precios
            .iter()
            .map(|x| FilaInformeUI {
                titulo: x.nombre.as_str().into(),
                detalle: format!(
                    "{} · {}",
                    impresion::fecha_local(&x.fecha),
                    x.usuario.as_deref().map_or("sin usuario".to_string(), |u| format!("por {u}"))
                )
                .into(),
                valor: self.dinero(x.precio_nuevo),
                extra: format!("antes {}", self.dinero(x.precio_anterior)).into(),
            })
            .collect();

        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_informe_periodo(indice);
        t.set_informe_precios(ModelRc::new(VecModel::from(precios)));
        t.set_informe_titulo(p.nombre().into());
        t.set_informe_barras(ModelRc::new(VecModel::from(barras)));
        t.set_informe_total(self.dinero(r.total_centimos));
        t.set_informe_tickets(r.tickets.to_string().into());
        t.set_informe_medio(self.dinero(if r.tickets > 0 { r.total_centimos / r.tickets } else { 0 }));
        t.set_informe_articulos(r.articulos.to_string().into());
        t.set_informe_anulados(match r.anulados {
            0 => "ningún ticket anulado".into(),
            1 => "1 ticket anulado".into(),
            n => format!("{n} tickets anulados").into(),
        });
        t.set_informe_top(ModelRc::new(VecModel::from(top)));
        t.set_informe_sin_ventas(ModelRc::new(VecModel::from(sin)));
        t.set_informe_vendedores(ModelRc::new(VecModel::from(vend)));
        t.set_inventario_valor(self.dinero(inv.valor_centimos));
        t.set_inventario_unidades(format!("{} unidades en stock", inv.unidades).into());
        t.set_inventario_productos(format!("{} productos activos", inv.productos).into());
        t.set_inventario_agotados(format!("{} agotados", inv.agotados).into());
    }

    fn exportar_excel(&self) {
        if !self.exigir_admin() {
            return;
        }
        let p = Periodo::desde_indice(self.ui().global::<Tienda>().get_informe_periodo());
        let pool = &self.pool;
        let datos = self.esperar(async {
            let desde = informes::inicio(pool, p).await?;
            Ok::<_, monquin_core::Error>((
                desde,
                informes::resumen(pool, desde).await?,
                informes::ventas_por_periodo(pool, p).await?,
                informes::lineas_vendidas(pool, desde).await?,
                informes::mas_vendidos(pool, desde, 1000).await?,
                informes::sin_ventas(pool, desde, 100_000).await?,
                informes::por_vendedor(pool, desde).await?,
                informes::valor_inventario(pool).await?,
                productos::buscar(pool, "", 100_000).await?,
                informes::cambios_precio(pool, desde, 100_000).await?,
            ))
        });
        let (desde, resumen, serie, lineas, top, sin_ventas, vendedores, inventario, productos, precios) = match datos {
            Ok(d) => d,
            Err(e) => return self.error(e),
        };

        let nombre = format!(
            "Informe MONQUIN {} ({}).xlsx",
            chrono::Local::now().format("%Y-%m-%d"),
            p.nombre().to_lowercase()
        );
        let mut dialogo = rfd::FileDialog::new()
            .set_title("Guardar informe de Excel")
            .set_file_name(&nombre)
            .add_filter("Libro de Excel", &["xlsx"]);
        if let Some(docs) = std::env::var_os("USERPROFILE").map(|h| Path::new(&h).join("Documents")) {
            if docs.is_dir() {
                dialogo = dialogo.set_directory(docs);
            }
        }
        let Some(mut ruta) = dialogo.save_file() else { return };
        if ruta.extension().is_none_or(|e| !e.eq_ignore_ascii_case("xlsx")) {
            ruta.set_extension("xlsx");
        }

        let c = self.config.borrow();
        let datos = exportar::Datos {
            negocio: &c.negocio,
            moneda: &c.moneda,
            periodo: p,
            desde,
            resumen,
            serie: &serie,
            lineas: &lineas,
            top: &top,
            sin_ventas: &sin_ventas,
            vendedores: &vendedores,
            inventario,
            productos: &productos,
            precios: &precios,
        };
        match exportar::guardar(&ruta, &datos) {
            Ok(()) => {
                let nombre = ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.aviso(format!("Informe guardado: {nombre}"), false);
                let _ = std::process::Command::new("explorer.exe").arg(&ruta).spawn();
            }
            Err(e) => self.aviso(format!("No se pudo guardar el informe: {e}. ¿Está abierto en Excel?"), true),
        }
    }

    // ----------------------------------------------------------- Ajustes

    fn cargar_ajustes(&self) {
        if !self.exigir_admin() {
            return;
        }
        let c = self.config.borrow();
        let i = &c.impresion;
        let mut impresoras = impresora::listar();
        let (destino, ip) = match &i.destino {
            Destino::Archivo => (0, String::new()),
            Destino::Red { ip, puerto } => {
                (1, if *puerto == 9100 { ip.clone() } else { format!("{ip}:{puerto}") })
            }
            Destino::Windows(nombre) => {
                // Si la impresora configurada no está conectada ahora, se muestra igual.
                let pos = match impresoras.iter().position(|n| n == nombre) {
                    Some(p) => p,
                    None => {
                        impresoras.push(nombre.clone());
                        impresoras.len() - 1
                    }
                };
                (pos as i32 + 2, String::new())
            }
        };
        let mut destinos: Vec<SharedString> =
            vec!["Sin impresora (guardar archivo de prueba)".into(), "Impresora de red (IP)".into()];
        destinos.extend(impresoras.iter().map(|n| SharedString::from(format!("USB/Windows: {n}"))));
        *self.impresoras.borrow_mut() = impresoras;

        let ui = self.ui();
        let t = ui.global::<Tienda>();
        t.set_destinos(ModelRc::new(VecModel::from(destinos)));
        t.set_ajustes(AjustesUI {
            negocio: c.negocio.as_str().into(),
            moneda: c.moneda.as_str().into(),
            ancho: c.ancho_ticket.to_string().into(),
            termica: i.termica,
            destino,
            ip: ip.into(),
            codificacion: if i.codificacion == Codificacion::Windows1252 { 1 } else { 0 },
            cortar: i.cortar,
            imprimir_al_cobrar: i.imprimir_al_cobrar,
            abrir_cajon: i.abrir_cajon,
        });
    }

    /// Convierte lo que hay en pantalla en configuración, o explica qué falla.
    fn leer_ajustes(&self, a: &AjustesUI) -> Result<(String, String, usize, Impresion), String> {
        let negocio = a.negocio.trim().to_string();
        if negocio.is_empty() {
            return Err("Escribe el nombre del negocio".into());
        }
        let moneda = a.moneda.trim().to_string();
        let ancho: usize = match a.ancho.trim().parse() {
            Ok(n) if (24..=80).contains(&n) => n,
            _ => return Err("Los caracteres por línea deben ser un número entre 24 y 80".into()),
        };
        let destino = match a.destino {
            0 => Destino::Archivo,
            1 => {
                let ip = a.ip.trim();
                if ip.is_empty() {
                    return Err("Escribe la IP de la impresora de red".into());
                }
                Destino::desde_texto(&format!("red:{ip}"))
            }
            n => match self.impresoras.borrow().get((n - 2).max(0) as usize) {
                Some(nombre) => Destino::Windows(nombre.clone()),
                None => return Err("Elige una impresora de la lista".into()),
            },
        };
        let impresion = Impresion {
            termica: a.termica,
            destino,
            codificacion: if a.codificacion == 1 { Codificacion::Windows1252 } else { Codificacion::Pc858 },
            cortar: a.cortar,
            imprimir_al_cobrar: a.imprimir_al_cobrar,
            abrir_cajon: a.abrir_cajon,
        };
        Ok((negocio, moneda, ancho, impresion))
    }

    fn guardar_ajustes(&self, a: &AjustesUI) -> bool {
        if !self.exigir_admin() {
            return false;
        }
        let (negocio, moneda, ancho, impresion) = match self.leer_ajustes(a) {
            Ok(v) => v,
            Err(msg) => {
                self.aviso(msg, true);
                return false;
            }
        };
        let resultado = {
            let mut c = self.config.borrow_mut();
            c.negocio = negocio;
            c.moneda = moneda;
            c.ancho_ticket = ancho;
            c.impresion = impresion;
            c.guardar()
        };
        match resultado {
            Ok(_) => {
                self.aviso("Ajustes guardados", false);
                // La moneda puede haber cambiado.
                self.refrescar_carrito();
                self.refrescar_resumen();
                self.buscar("");
                true
            }
            Err(e) => {
                self.aviso(format!("No se pudieron guardar los ajustes: {e}"), true);
                false
            }
        }
    }

    fn probar_impresora(&self, a: &AjustesUI) {
        if !self.exigir_admin() {
            return;
        }
        let (negocio, _, ancho, i) = match self.leer_ajustes(a) {
            Ok(v) => v,
            Err(msg) => return self.aviso(msg, true),
        };
        if i.termica {
            let opciones = OpcionesEscPos { codificacion: i.codificacion, cortar: i.cortar, abrir_cajon: false };
            self.enviar_termica(&i, &escpos::pagina_prueba(&negocio, ancho, &opciones), "prueba-impresora");
        } else {
            let carpeta = self.config.borrow().carpeta_tickets.clone();
            let ruta = carpeta.join("prueba-impresora.txt");
            let regla: String = (0..ancho).map(|n| char::from(b'0' + ((n + 1) % 10) as u8)).collect();
            let texto = format!("{negocio}\nPágina de prueba\n{regla}\nTildes: áéíóú ñ Ñ ¿? ¡! €\n");
            match std::fs::create_dir_all(&carpeta).and_then(|_| std::fs::write(&ruta, texto)) {
                Ok(()) => imprimir_con_windows(&ruta, |msg, err| self.aviso(msg, err)),
                Err(e) => self.aviso(format!("No se pudo preparar la prueba: {e}"), true),
            }
        }
    }

    fn abrir_cajon(&self, a: &AjustesUI) {
        if !self.exigir_admin() {
            return;
        }
        match self.leer_ajustes(a) {
            Ok((_, _, _, i)) if i.termica => self.enviar_termica(&i, &escpos::abrir_cajon(), "abrir-cajon"),
            Ok(_) => self.aviso("El cajón se abre a través de la impresora térmica: actívala primero", true),
            Err(msg) => self.aviso(msg, true),
        }
    }
}

/// Imprime un .txt con la impresora predeterminada de Windows (Bloc de notas).
fn imprimir_con_windows(ruta: &Path, aviso: impl Fn(String, bool)) {
    match std::process::Command::new("notepad.exe").arg("/p").arg(ruta).spawn() {
        Ok(_) => aviso("Ticket enviado a la impresora".into(), false),
        Err(e) => aviso(format!("Ticket guardado, pero no se pudo imprimir: {e}"), true),
    }
}
