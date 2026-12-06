//! Ventana de configuración de la conexión (primer arranque o si falla la BD).

use std::cell::RefCell;
use std::rc::Rc;

use monquin_core::db;
use slint::{ComponentHandle, SharedString};
use tokio::runtime::Runtime;

use crate::config::Config;
use crate::{controlador, AppWindow, ConfiguracionWindow};

struct Estado {
    rt: Rc<Runtime>,
    config: RefCell<Config>,
    /// Mantiene viva la ventana principal una vez abierta.
    principal: RefCell<Option<AppWindow>>,
}

pub fn crear(rt: Rc<Runtime>, config: Config, detalle: String) -> Result<ConfiguracionWindow, slint::PlatformError> {
    let w = ConfiguracionWindow::new()?;
    if let Some(img) = controlador::imagen_propia("icono.png") {
        w.set_icono(img);
    }

    let datos = config.database_url.as_deref().and_then(db::leer_url);
    w.set_servidor(datos.as_ref().map_or("localhost".into(), |d| d.servidor.clone()).into());
    w.set_puerto(datos.as_ref().map_or(5432, |d| d.puerto).to_string().into());
    w.set_base(datos.as_ref().map_or("monquin".into(), |d| d.base.clone()).into());
    w.set_usuario(datos.as_ref().map_or("monquin".into(), |d| d.usuario.clone()).into());
    if !detalle.is_empty() {
        w.set_mensaje(detalle.into());
        w.set_es_error(true);
    }

    let estado = Rc::new(Estado { rt, config: RefCell::new(config), principal: RefCell::new(None) });

    let (e, debil) = (estado.clone(), w.as_weak());
    w.on_conectar(move || {
        let w = debil.unwrap();
        let Some(puerto) = puerto(&w) else { return };
        let url = db::construir_url(&w.get_servidor(), puerto, &w.get_usuario(), &w.get_clave(), &w.get_base());
        conectar_y_abrir(&e, &w, url);
    });

    let (e, debil) = (estado.clone(), w.as_weak());
    w.on_crear(move || {
        let w = debil.unwrap();
        let Some(puerto) = puerto(&w) else { return };
        if w.get_clave_admin().is_empty() {
            return error(&w, "Escribe la contraseña del usuario «postgres».");
        }
        let servidor = w.get_servidor();
        let url_admin = db::construir_url(&servidor, puerto, "postgres", &w.get_clave_admin(), "postgres");
        let clave = generar_clave();
        let (base, usuario) = (w.get_base().trim().to_string(), w.get_usuario().trim().to_string());
        match e.rt.block_on(db::crear_base_de_datos(&url_admin, &base, &usuario, &clave)) {
            Ok(()) => {
                w.set_clave(clave.as_str().into());
                w.set_clave_admin(SharedString::new());
                let url = db::construir_url(&servidor, puerto, &usuario, &clave, &base);
                conectar_y_abrir(&e, &w, url);
            }
            Err(err) => error(&w, &err.explicacion()),
        }
    });

    Ok(w)
}

fn conectar_y_abrir(e: &Rc<Estado>, w: &ConfiguracionWindow, url: String) {
    let pool = match e.rt.block_on(db::conectar(&url)) {
        Ok(p) => p,
        Err(err) => return error(w, &err.explicacion()),
    };
    let config = {
        let mut c = e.config.borrow_mut();
        c.database_url = Some(url);
        if let Err(err) = c.guardar() {
            return error(w, &format!("Conectado, pero no se pudo guardar la configuración: {err}"));
        }
        c.clone()
    };
    match controlador::crear(e.rt.clone(), pool, config) {
        Ok(app) => {
            let _ = app.show();
            *e.principal.borrow_mut() = Some(app);
            let _ = w.hide();
        }
        Err(err) => error(w, &format!("No se pudo abrir la ventana principal: {err}")),
    }
}

fn puerto(w: &ConfiguracionWindow) -> Option<u16> {
    match w.get_puerto().trim().parse() {
        Ok(p) => Some(p),
        Err(_) => {
            error(w, "El puerto debe ser un número (normalmente 5432).");
            None
        }
    }
}

fn error(w: &ConfiguracionWindow, msg: &str) {
    w.set_mensaje(msg.into());
    w.set_es_error(true);
}

/// Contraseña aleatoria de 32 caracteres para el usuario interno de la BD.
fn generar_clave() -> String {
    const ALFABETO: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("generador aleatorio del sistema");
    bytes.iter().map(|b| ALFABETO[*b as usize % ALFABETO.len()] as char).collect()
}
