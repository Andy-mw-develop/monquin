//! Caja: buscar productos, ticket en curso y cobrar.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::response::{Html, Response};
use axum::Form;
use maud::{html, Markup};
use monquin_core::escpos;
use monquin_core::modelos::{LineaVenta, Producto};
use monquin_core::{impresion, productos, ventas};
use serde::Deserialize;

use crate::estado::Estado;
use crate::paginas::tickets::{enviar_termica, imprimir_detalle};
use crate::peticion::{ir, Yo};
use crate::vista::{dinero, pagina, Seccion};

const LIMITE: i64 = 40;

#[derive(Deserialize, Default)]
pub struct Busqueda {
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
pub struct FormId {
    id: i64,
}

pub async fn ver(State(st): State<Arc<Estado>>, yo: Yo, Query(b): Query<Busqueda>) -> Response {
    let resultados = lista_resultados(&st, &b.q).await;
    let carrito = st.con_sesion(&yo.token, |s| s.carrito.clone()).unwrap_or_default();
    let total: i64 = carrito.iter().map(|(p, c)| p.precio_centimos * *c as i64).sum();
    let articulos: i32 = carrito.iter().map(|(_, c)| c).sum();

    let contenido = html! {
        div.tarjeta {
            form method="post" action="/venta/codigo" {
                div.en-linea {
                    input name="q" value=(b.q) placeholder="Buscar por código o nombre…" autocomplete="off"
                        data-vivo="/venta/resultados?q=" data-destino="resultados";
                    button type="submit" { "Añadir" }
                }
            }
            div #resultados { (resultados) }
        }
        div.tarjeta {
            div.total {
                h2 { "Ticket actual" }
                span.suave { (articulos) " artículos" }
            }
            @if carrito.is_empty() {
                p.suave { "Busca un producto y pulsa «+» para añadirlo." }
            }
            @for (i, (p, cantidad)) in carrito.iter().enumerate() {
                div.fila {
                    div.crece {
                        div.nombre { (p.nombre) }
                        small.suave { (dinero(&st, p.precio_centimos)) " c/u" }
                    }
                    div.cantidad {
                        form method="post" action={ "/venta/linea/" (i) "/menos" } { button.mini { "−" } }
                        b { (cantidad) }
                        form method="post" action={ "/venta/linea/" (i) "/mas" } { button.mini { "+" } }
                    }
                    div.dcha style="min-width:76px" { b { (dinero(&st, p.precio_centimos * *cantidad as i64)) } }
                    form method="post" action={ "/venta/linea/" (i) "/quitar" } { button.mini.peligro { "×" } }
                }
            }
            div.total { span.suave { "TOTAL" } b { (dinero(&st, total)) } }
            @if !carrito.is_empty() {
                div.botones {
                    form method="post" action="/venta/vaciar" data-confirmar="¿Vaciar el ticket?" {
                        button.peligro.ancho { "Vaciar" }
                    }
                    form method="post" action="/venta/cobrar" style="flex:2" {
                        button.primario.ancho style="font-size:18px" { "Cobrar " (dinero(&st, total)) }
                    }
                }
            }
        }
    };
    pagina(&st, &yo, Seccion::Venta, "Nueva venta", contenido).await
}

/// Solo la lista de resultados (para la búsqueda mientras se escribe).
pub async fn resultados(State(st): State<Arc<Estado>>, _yo: Yo, Query(b): Query<Busqueda>) -> Html<String> {
    Html(lista_resultados(&st, &b.q).await.into_string())
}

async fn lista_resultados(st: &Estado, q: &str) -> Markup {
    let lista = productos::buscar(&st.pool, q, LIMITE).await.unwrap_or_default();
    html! {
        @if lista.is_empty() {
            p.suave { "No hay productos con «" (q) "»." }
        }
        @for p in &lista {
            div.fila {
                div.crece {
                    div.nombre { (p.nombre) }
                    small.suave { (p.codigo) }
                }
                (insignia_stock(p))
                div.dcha { b { (dinero(st, p.precio_centimos)) } }
                form method="post" action="/venta/agregar" {
                    input type="hidden" name="id" value=(p.id);
                    button.mini.primario disabled[p.stock <= 0] { "+" }
                }
            }
        }
    }
}

pub fn insignia_stock(p: &Producto) -> Markup {
    html! {
        @if p.stock <= 0 {
            span.insignia.mal { "Agotado" }
        } @else if p.stock <= 5 {
            span.insignia.aviso-i { "Stock " (p.stock) }
        } @else {
            span.insignia { "Stock " (p.stock) }
        }
    }
}

pub async fn agregar(State(st): State<Arc<Estado>>, yo: Yo, Form(f): Form<FormId>) -> Response {
    match productos::por_id(&st.pool, f.id).await {
        Ok(p) => agregar_producto(&st, &yo, p),
        Err(e) => st.avisar(&yo.token, e.to_string(), true),
    }
    ir("/venta")
}

/// Enter en el buscador: código exacto (lector de barras) o único resultado.
pub async fn por_codigo(State(st): State<Arc<Estado>>, yo: Yo, Form(b): Form<Busqueda>) -> Response {
    let texto = b.q.trim();
    if texto.is_empty() {
        return ir("/venta");
    }
    match productos::por_codigo(&st.pool, texto).await {
        Ok(Some(p)) => {
            agregar_producto(&st, &yo, p);
            ir("/venta")
        }
        _ => match productos::buscar(&st.pool, texto, 2).await {
            Ok(mut l) if l.len() == 1 => {
                agregar_producto(&st, &yo, l.remove(0));
                ir("/venta")
            }
            Ok(l) if l.is_empty() => {
                st.avisar(&yo.token, format!("No existe ningún producto «{texto}»"), true);
                ir("/venta")
            }
            _ => ir(&format!("/venta?q={}", codificar(texto))),
        },
    }
}

fn agregar_producto(st: &Estado, yo: &Yo, p: Producto) {
    let error = st
        .con_sesion(&yo.token, |s| {
            let en_carrito = s.carrito.iter().find(|(x, _)| x.id == p.id).map_or(0, |(_, c)| *c);
            if en_carrito + 1 > p.stock {
                return Some(format!("Sin stock de «{}» (disponible: {})", p.nombre, p.stock));
            }
            match s.carrito.iter_mut().find(|(x, _)| x.id == p.id) {
                Some(item) => {
                    item.1 += 1;
                    item.0 = p;
                }
                None => s.carrito.push((p, 1)),
            }
            None
        })
        .flatten();
    if let Some(e) = error {
        st.avisar(&yo.token, e, true);
    }
}

pub async fn linea(State(st): State<Arc<Estado>>, yo: Yo, Path((i, accion)): Path<(usize, String)>) -> Response {
    let error = st
        .con_sesion(&yo.token, |s| {
            let Some(item) = s.carrito.get_mut(i) else { return None };
            match accion.as_str() {
                "mas" if item.1 + 1 > item.0.stock => {
                    Some(format!("Sin stock de «{}» (disponible: {})", item.0.nombre, item.0.stock))
                }
                "mas" => {
                    item.1 += 1;
                    None
                }
                "menos" => {
                    item.1 -= 1;
                    if item.1 <= 0 {
                        s.carrito.remove(i);
                    }
                    None
                }
                "quitar" => {
                    s.carrito.remove(i);
                    None
                }
                _ => None,
            }
        })
        .flatten();
    if let Some(e) = error {
        st.avisar(&yo.token, e, true);
    }
    ir("/venta")
}

pub async fn vaciar(State(st): State<Arc<Estado>>, yo: Yo) -> Response {
    st.con_sesion(&yo.token, |s| s.carrito.clear());
    ir("/venta")
}

pub async fn cobrar(State(st): State<Arc<Estado>>, yo: Yo) -> Response {
    let lineas: Vec<LineaVenta> = st
        .con_sesion(&yo.token, |s| {
            s.carrito.iter().map(|(p, c)| LineaVenta { producto_id: p.id, cantidad: *c }).collect()
        })
        .unwrap_or_default();
    if lineas.is_empty() {
        return ir("/venta");
    }
    match ventas::registrar_venta(&st.pool, &lineas, "movil", yo.id()).await {
        Ok(d) => {
            st.con_sesion(&yo.token, |s| s.carrito.clear());
            let i = st.config().impresion;
            let cajon = i.termica && i.abrir_cajon;
            let numero = impresion::numero_ticket(d.ticket.id);
            if i.imprimir_al_cobrar {
                let (msg, error) = imprimir_detalle(&st, &d, cajon);
                st.avisar(&yo.token, format!("Venta registrada · Nº {numero}. {msg}"), error);
            } else {
                if cajon {
                    let _ = enviar_termica(&st, &escpos::abrir_cajon(), "cajon");
                }
                st.avisar(&yo.token, format!("Venta registrada · Ticket Nº {numero}"), false);
            }
            ir(&format!("/tickets/{}", d.ticket.id))
        }
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            ir("/venta")
        }
    }
}

/// Codifica un texto para ponerlo en una URL.
pub fn codificar(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

