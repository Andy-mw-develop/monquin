//! Quién hace cada petición: dirección de origen y usuario con sesión abierta.
//!
//! Reglas de acceso (se comprueban en CADA petición, no solo al entrar):
//! - Desde internet: nada.
//! - Desde la red de la tienda: cualquier usuario con su PIN.
//! - Desde Tailscale (fuera de la tienda): solo administradores.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use monquin_core::modelos::Usuario;

use crate::estado::{Estado, Origen, COOKIE};
use crate::vista;

/// Dirección del celular y si está en la tienda o en Tailscale.
pub struct Ip(pub IpAddr, pub Origen);

impl FromRequestParts<Arc<Estado>> for Ip {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _st: &Arc<Estado>) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())
            .ok_or_else(|| StatusCode::INTERNAL_SERVER_ERROR.into_response())?;
        let origen = Origen::de(ip);
        if origen == Origen::Prohibido {
            return Err(prohibido("MONQUIN solo atiende a la red de la tienda y a Tailscale."));
        }
        Ok(Ip(ip, origen))
    }
}

/// Usuario con sesión abierta. Sin sesión, lleva a la pantalla de acceso.
pub struct Yo {
    pub token: String,
    pub usuario: Usuario,
}

impl Yo {
    pub fn id(&self) -> Option<i64> {
        Some(self.usuario.id)
    }
}

impl FromRequestParts<Arc<Estado>> for Yo {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, st: &Arc<Estado>) -> Result<Self, Self::Rejection> {
        let Ip(_, origen) = Ip::from_request_parts(parts, st).await?;
        let token = leer_cookie(&parts.headers).ok_or_else(|| Redirect::to("/acceso").into_response())?;
        let (usuario, _) = st.usuario(&token).ok_or_else(|| Redirect::to("/acceso").into_response())?;
        // Un empleado no puede usar MONQUIN desde fuera, aunque su sesión se
        // abriera en la tienda.
        if origen == Origen::Tailscale && !usuario.es_admin() {
            st.cerrar_sesion(&token);
            return Err(Redirect::to("/acceso").into_response());
        }
        Ok(Yo { token, usuario })
    }
}

/// Usuario administrador. Si no lo es, página de «no permitido».
pub struct Admin(pub Yo);

impl FromRequestParts<Arc<Estado>> for Admin {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, st: &Arc<Estado>) -> Result<Self, Self::Rejection> {
        let yo = Yo::from_request_parts(parts, st).await?;
        if !yo.usuario.es_admin() {
            return Err(prohibido("Solo un administrador puede hacer esto."));
        }
        Ok(Admin(yo))
    }
}

pub fn leer_cookie(headers: &HeaderMap) -> Option<String> {
    let cabecera = headers.get(header::COOKIE)?.to_str().ok()?;
    cabecera
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
        .filter(|v| v.len() == 64 && v.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Cookie de sesión: no la lee JavaScript y no se envía desde otras webs.
pub fn cookie_sesion(token: &str) -> String {
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=43200")
}

pub fn cookie_borrar() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0")
}

/// Redirección después de un formulario (el botón «atrás» no lo reenvía).
pub fn ir(url: &str) -> Response {
    Redirect::to(url).into_response()
}

pub fn prohibido(texto: &str) -> Response {
    (StatusCode::FORBIDDEN, vista::mensaje_suelto("No permitido", texto)).into_response()
}
