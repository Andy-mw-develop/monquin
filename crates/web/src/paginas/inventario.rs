//! Inventario: lista, ficha de producto, entrada de mercancía (todos) y
//! alta, edición y baja (solo administradores).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::response::{Html, Response};
use axum::Form;
use maud::{html, Markup};
use monquin_core::modelos::{DatosProducto, Producto};
use monquin_core::{dinero, productos};
use serde::Deserialize;

use crate::estado::Estado;
use crate::paginas::venta::insignia_stock;
use crate::peticion::{ir, Admin, Yo};
use crate::vista::{dinero as dinero_txt, pagina, Seccion};

const LIMITE: i64 = 5000;

#[derive(Deserialize, Default)]
pub struct Filtro {
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
pub struct FormProducto {
    #[serde(default)]
    id: Option<i64>,
    codigo: String,
    nombre: String,
    precio: String,
    #[serde(default)]
    stock: String,
}

#[derive(Deserialize)]
pub struct FormCantidad {
    cantidad: String,
}

pub async fn lista(State(st): State<Arc<Estado>>, yo: Yo, Query(f): Query<Filtro>) -> Response {
    let filas = filas(&st, &f.q).await;
    let contenido = html! {
        div.en-linea style="margin-bottom:12px" {
            input value=(f.q) placeholder="Filtrar por código o nombre…" autocomplete="off"
                data-vivo="/inventario/lista?q=" data-destino="productos";
            @if yo.usuario.es_admin() {
                a.boton.primario href="/inventario/nuevo" style="flex:0 0 auto" { "+ Nuevo" }
            }
        }
        div.tarjeta #productos { (filas) }
    };
    pagina(&st, &yo, Seccion::Inventario, "Inventario", contenido).await
}

pub async fn lista_parcial(State(st): State<Arc<Estado>>, _yo: Yo, Query(f): Query<Filtro>) -> Html<String> {
    Html(filas(&st, &f.q).await.into_string())
}

async fn filas(st: &Estado, q: &str) -> Markup {
    let lista = productos::buscar(&st.pool, q, LIMITE).await.unwrap_or_default();
    html! {
        @if lista.is_empty() { p.suave { "No hay productos." } }
        @for p in &lista {
            a.fila href={ "/inventario/" (p.id) } style="color:inherit" {
                div.crece {
                    div.nombre { (p.nombre) }
                    small.suave { (p.codigo) }
                }
                (insignia_stock(p))
                div.dcha style="min-width:70px" { b { (dinero_txt(st, p.precio_centimos)) } }
            }
        }
    }
}

/// Ficha de un producto: entrada de stock y, para administradores, editar y dar de baja.
pub async fn ficha(State(st): State<Arc<Estado>>, yo: Yo, Path(id): Path<i64>) -> Response {
    let p = match productos::por_id(&st.pool, id).await {
        Ok(p) => p,
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            return ir("/inventario");
        }
    };
    let admin = yo.usuario.es_admin();
    let contenido = html! {
        div.tarjeta {
            div.fila {
                div.crece {
                    div.nombre { (p.nombre) }
                    small.suave { (p.codigo) }
                }
                (insignia_stock(&p))
                b { (dinero_txt(&st, p.precio_centimos)) }
            }
        }
        div.tarjeta {
            h2 { "Entrada de mercancía" }
            form method="post" action={ "/inventario/" (p.id) "/stock" } {
                label { "Unidades que entran" }
                div.en-linea {
                    input name="cantidad" type="number" inputmode="numeric" min="1" required placeholder="Ej. 24";
                    button.primario type="submit" style="flex:0 0 auto" { "Añadir" }
                }
            }
        }
        @if admin {
            div.tarjeta {
                h2 { "Editar producto" }
                (formulario(Some(&p)))
            }
            form method="post" action={ "/inventario/" (p.id) "/baja" }
                data-confirmar="¿Dar de baja el producto? Dejará de aparecer en ventas e inventario. Los tickets antiguos se conservan." {
                button.peligro.ancho { "Dar de baja" }
            }
        }
        div style="margin-top:10px" { a.boton.ancho href="/inventario" { "← Inventario" } }
    };
    pagina(&st, &yo, Seccion::Inventario, "Producto", contenido).await
}

pub async fn nuevo(State(st): State<Arc<Estado>>, Admin(yo): Admin) -> Response {
    let contenido = html! {
        div.tarjeta { (formulario(None)) }
        a.boton.ancho href="/inventario" { "Cancelar" }
    };
    pagina(&st, &yo, Seccion::Inventario, "Nuevo producto", contenido).await
}

fn formulario(p: Option<&Producto>) -> Markup {
    html! {
        form method="post" action="/inventario/guardar" {
            @if let Some(p) = p { input type="hidden" name="id" value=(p.id); }
            label { "Código o código de barras" }
            input name="codigo" required value=(p.map(|p| p.codigo.as_str()).unwrap_or(""));
            label { "Nombre" }
            input name="nombre" required value=(p.map(|p| p.nombre.as_str()).unwrap_or(""));
            div.dos {
                div {
                    label { "Precio de venta" }
                    input name="precio" inputmode="decimal" required placeholder="Ej. 1,50"
                        value=(p.map(|p| dinero::formatear(p.precio_centimos)).unwrap_or_default());
                }
                div {
                    label { "Stock (unidades)" }
                    input name="stock" type="number" inputmode="numeric" min="0"
                        value=(p.map(|p| p.stock).unwrap_or(0));
                }
            }
            div.botones { button.primario type="submit" { "Guardar" } }
        }
    }
}

pub async fn guardar(State(st): State<Arc<Estado>>, Admin(yo): Admin, Form(f): Form<FormProducto>) -> Response {
    let volver = f.id.map_or("/inventario/nuevo".to_string(), |id| format!("/inventario/{id}"));
    let precio_centimos = match dinero::parsear(&f.precio) {
        Ok(v) => v,
        Err(e) => {
            st.avisar(&yo.token, e, true);
            return ir(&volver);
        }
    };
    let stock: i32 = match f.stock.trim() {
        "" => 0,
        s => match s.parse() {
            Ok(v) => v,
            Err(_) => {
                st.avisar(&yo.token, "El stock debe ser un número entero", true);
                return ir(&volver);
            }
        },
    };
    let datos = DatosProducto { codigo: f.codigo, nombre: f.nombre, precio_centimos, stock };
    let r = match f.id {
        Some(id) => productos::actualizar(&st.pool, id, &datos, yo.id()).await,
        None => productos::crear(&st.pool, &datos, yo.id()).await,
    };
    match r {
        Ok(p) => {
            st.avisar(&yo.token, format!("Guardado «{}»", p.nombre), false);
            ir(&format!("/inventario/{}", p.id))
        }
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            ir(&volver)
        }
    }
}

pub async fn entrada(
    State(st): State<Arc<Estado>>,
    yo: Yo,
    Path(id): Path<i64>,
    Form(f): Form<FormCantidad>,
) -> Response {
    match f.cantidad.trim().parse::<i32>() {
        Ok(cantidad) => match productos::entrada_stock(&st.pool, id, cantidad, yo.id()).await {
            Ok(p) => st.avisar(&yo.token, format!("+{cantidad} uds. de «{}» · stock: {}", p.nombre, p.stock), false),
            Err(e) => st.avisar(&yo.token, e.to_string(), true),
        },
        Err(_) => st.avisar(&yo.token, "Escribe un número entero de unidades", true),
    }
    ir(&format!("/inventario/{id}"))
}

pub async fn baja(State(st): State<Arc<Estado>>, Admin(yo): Admin, Path(id): Path<i64>) -> Response {
    match productos::desactivar(&st.pool, id).await {
        Ok(()) => {
            st.avisar(&yo.token, "Producto dado de baja", false);
            ir("/inventario")
        }
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            ir(&format!("/inventario/{id}"))
        }
    }
}
