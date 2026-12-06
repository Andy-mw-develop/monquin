//! Entrar con usuario y PIN, primer administrador, recuperar PIN y salir.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Form;
use maud::{html, Markup};
use monquin_core::modelos::{Rol, Usuario};
use monquin_core::usuarios;
use serde::Deserialize;

use crate::estado::{Estado, Origen};
use crate::peticion::{cookie_borrar, cookie_sesion, ir, leer_cookie, Ip};
use crate::vista::suelta;

#[derive(Deserialize)]
pub struct FormPin {
    pin: String,
}

#[derive(Deserialize)]
pub struct FormPrimerAdmin {
    nombre: String,
    pin: String,
    pin2: String,
}

#[derive(Deserialize)]
pub struct FormRecuperar {
    codigo: String,
    pin: String,
    pin2: String,
}

/// Lista de usuarios para elegir (desde fuera de la tienda, solo administradores).
pub async fn inicio(State(st): State<Arc<Estado>>, Ip(_, origen): Ip, headers: HeaderMap) -> Response {
    if let Some(t) = leer_cookie(&headers) {
        if st.usuario(&t).is_some() {
            return ir("/venta");
        }
    }
    let lista = match usuarios::listar(&st.pool).await {
        Ok(l) => l,
        Err(e) => return error_suelto(&e.to_string()),
    };
    if lista.is_empty() {
        return primer_admin_form(None).into_response();
    }
    let remoto = origen == Origen::Tailscale;
    suelta(
        "Entrar",
        html! {
            h2 { "¿Quién va a usar la caja?" }
            @if remoto {
                p.suave { "Estás fuera de la tienda: solo pueden entrar administradores." }
            }
            div.usuarios {
                @for u in lista.iter().filter(|u| !remoto || u.es_admin()) {
                    a.usuario href={ "/acceso/" (u.id) } {
                        span.inicial { (u.nombre.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()) }
                        span.crece.nombre { (u.nombre) }
                        span.insignia.azul[u.es_admin()] { (u.rol.nombre()) }
                    }
                }
            }
        },
    )
    .into_response()
}

pub async fn pin_form(State(st): State<Arc<Estado>>, Ip(_, origen): Ip, Path(id): Path<i64>) -> Response {
    match buscar(&st, id).await {
        Some(u) if origen == Origen::Tailscale && !u.es_admin() => solo_admins(),
        Some(u) => pin_pagina(&u, None).into_response(),
        None => ir("/acceso"),
    }
}

pub async fn entrar(
    State(st): State<Arc<Estado>>,
    Ip(ip, origen): Ip,
    Path(id): Path<i64>,
    Form(f): Form<FormPin>,
) -> Response {
    let Some(u) = buscar(&st, id).await else { return ir("/acceso") };
    if origen == Origen::Tailscale && !u.es_admin() {
        return solo_admins();
    }
    if let Some(s) = st.espera(ip) {
        return pin_pagina(&u, Some(&format!("Demasiados intentos. Espera {s} segundos."))).into_response();
    }
    match usuarios::iniciar_sesion(&st.pool, id, f.pin.trim()).await {
        Ok(Some(u)) => {
            st.acierto(ip);
            con_sesion(&st, u, origen, ir("/venta"))
        }
        Ok(None) => {
            let msg = if st.fallo(ip) {
                "PIN incorrecto. Demasiados intentos: espera 30 segundos."
            } else {
                "PIN incorrecto"
            };
            pin_pagina(&u, Some(msg)).into_response()
        }
        Err(e) => pin_pagina(&u, Some(&e.to_string())).into_response(),
    }
}

pub async fn primer_admin(State(st): State<Arc<Estado>>, Ip(_, origen): Ip, Form(f): Form<FormPrimerAdmin>) -> Response {
    if f.pin.trim() != f.pin2.trim() {
        return primer_admin_form(Some("Los dos PIN no coinciden")).into_response();
    }
    match usuarios::hay_usuarios(&st.pool).await {
        Ok(false) => {}
        Ok(true) => return ir("/acceso"),
        Err(e) => return error_suelto(&e.to_string()),
    }
    let u = match usuarios::crear(&st.pool, &f.nombre, f.pin.trim(), Rol::Admin).await {
        Ok(u) => u,
        Err(e) => return primer_admin_form(Some(&e.to_string())).into_response(),
    };
    match usuarios::generar_codigo_recuperacion(&st.pool, Some(u.id)).await {
        Ok(codigo) => con_sesion(&st, u, origen, pagina_codigo(&codigo).into_response()),
        Err(_) => con_sesion(&st, u, origen, ir("/venta")),
    }
}

pub async fn recuperar_form(State(st): State<Arc<Estado>>, Path(id): Path<i64>) -> Response {
    match buscar(&st, id).await {
        Some(u) if u.es_admin() => recuperar_pagina(&u, None).into_response(),
        _ => ir("/acceso"),
    }
}

pub async fn recuperar(
    State(st): State<Arc<Estado>>,
    Ip(ip, origen): Ip,
    Path(id): Path<i64>,
    Form(f): Form<FormRecuperar>,
) -> Response {
    let Some(u) = buscar(&st, id).await.filter(Usuario::es_admin) else { return ir("/acceso") };
    if let Some(s) = st.espera(ip) {
        return recuperar_pagina(&u, Some(&format!("Demasiados intentos. Espera {s} segundos."))).into_response();
    }
    if f.pin.trim() != f.pin2.trim() {
        return recuperar_pagina(&u, Some("Los dos PIN no coinciden")).into_response();
    }
    match usuarios::recuperar_pin(&st.pool, id, &f.codigo, f.pin.trim()).await {
        Ok(Some(u)) => {
            st.acierto(ip);
            let siguiente = match usuarios::generar_codigo_recuperacion(&st.pool, Some(u.id)).await {
                Ok(c) => pagina_codigo(&c).into_response(),
                Err(_) => ir("/venta"),
            };
            con_sesion(&st, u, origen, siguiente)
        }
        Ok(None) => {
            let msg = if st.fallo(ip) {
                "Código incorrecto. Demasiados intentos: espera 30 segundos."
            } else {
                "Código incorrecto"
            };
            recuperar_pagina(&u, Some(msg)).into_response()
        }
        Err(e) => recuperar_pagina(&u, Some(&e.to_string())).into_response(),
    }
}

pub async fn salir(State(st): State<Arc<Estado>>, headers: HeaderMap) -> Response {
    if let Some(t) = leer_cookie(&headers) {
        st.cerrar_sesion(&t);
    }
    let mut r = ir("/acceso");
    r.headers_mut().insert(header::SET_COOKIE, cookie_borrar().parse().expect("cookie"));
    r
}

/// Página que enseña el código de recuperación una sola vez.
pub fn pagina_codigo(codigo: &str) -> axum::response::Html<String> {
    suelta(
        "Código de recuperación",
        html! {
            div.tarjeta {
                h2 { "Código de recuperación" }
                p.suave { "Si un administrador olvida su PIN, con este código puede poner uno nuevo («¿Olvidaste tu PIN?»)." }
                div.codigo { (codigo) }
                p style="color:#f59e0b" {
                    "Apúntalo en papel y guárdalo lejos de la caja. No se volverá a mostrar. "
                    "Sirve una vez; si generas otro, este deja de valer."
                }
                a.boton.primario.ancho href="/venta" { "Ya lo he apuntado" }
            }
        },
    )
}

// ------------------------------------------------------------- ayudas

fn con_sesion(st: &Estado, u: Usuario, origen: Origen, mut respuesta: Response) -> Response {
    let token = st.abrir_sesion(u, origen == Origen::Tailscale);
    respuesta.headers_mut().insert(header::SET_COOKIE, cookie_sesion(&token).parse().expect("cookie"));
    respuesta
}

async fn buscar(st: &Estado, id: i64) -> Option<Usuario> {
    usuarios::listar(&st.pool).await.ok()?.into_iter().find(|u| u.id == id)
}

fn error_linea(error: Option<&str>) -> Markup {
    html! { @if let Some(e) = error { div.aviso.error { (e) } } }
}

fn pin_pagina(u: &Usuario, error: Option<&str>) -> axum::response::Html<String> {
    suelta(
        "Entrar",
        html! {
            div.tarjeta {
                h2 { "Hola, " (u.nombre) }
                (error_linea(error))
                form method="post" action={ "/acceso/" (u.id) } {
                    label for="pin" { "PIN" }
                    input #pin name="pin" type="password" inputmode="numeric" pattern="[0-9]*"
                        autocomplete="off" maxlength="8" required autofocus;
                    div.botones { button.primario type="submit" { "Entrar" } }
                }
                div.botones {
                    a.boton href="/acceso" { "← Otro usuario" }
                    @if u.es_admin() {
                        a.boton href={ "/acceso/" (u.id) "/recuperar" } { "¿Olvidaste tu PIN?" }
                    }
                }
            }
        },
    )
}

fn recuperar_pagina(u: &Usuario, error: Option<&str>) -> axum::response::Html<String> {
    suelta(
        "Recuperar PIN",
        html! {
            div.tarjeta {
                h2 { "Recuperar el PIN de " (u.nombre) }
                p.suave { "Escribe el código de recuperación que apuntaste y elige un PIN nuevo. El código sirve una vez: después te daremos otro." }
                (error_linea(error))
                form method="post" action={ "/acceso/" (u.id) "/recuperar" } {
                    label { "Código de recuperación" }
                    input name="codigo" autocomplete="off" autocapitalize="characters" placeholder="XXXX-XXXX-XXXX-XXXX" required autofocus;
                    div.dos {
                        div { label { "PIN nuevo" } input name="pin" type="password" inputmode="numeric" maxlength="8" required; }
                        div { label { "Repite el PIN" } input name="pin2" type="password" inputmode="numeric" maxlength="8" required; }
                    }
                    div.botones {
                        a.boton href={ "/acceso/" (u.id) } { "← Volver" }
                        button.primario type="submit" { "Cambiar PIN y entrar" }
                    }
                }
            }
        },
    )
}

fn primer_admin_form(error: Option<&str>) -> axum::response::Html<String> {
    suelta(
        "Primer arranque",
        html! {
            div.tarjeta {
                h2 { "Primer arranque" }
                p.suave { "Crea tu usuario de administrador. Con él podrás añadir empleados, ver informes y cambiar los ajustes." }
                (error_linea(error))
                form method="post" action="/primer-admin" {
                    label { "Tu nombre" }
                    input name="nombre" required autofocus;
                    div.dos {
                        div { label { "PIN (4 a 8 números)" } input name="pin" type="password" inputmode="numeric" maxlength="8" required; }
                        div { label { "Repite el PIN" } input name="pin2" type="password" inputmode="numeric" maxlength="8" required; }
                    }
                    div.botones { button.primario type="submit" { "Crear y entrar" } }
                }
            }
        },
    )
}

fn solo_admins() -> Response {
    crate::peticion::prohibido("Desde fuera de la tienda solo pueden entrar administradores.")
}

fn error_suelto(texto: &str) -> Response {
    crate::vista::mensaje_suelto("Error", texto).into_response()
}
