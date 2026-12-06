//! Usuarios y código de recuperación (solo administradores).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Form;
use maud::html;
use monquin_core::modelos::{Rol, Usuario};
use monquin_core::usuarios;
use serde::Deserialize;

use crate::estado::Estado;
use crate::paginas::acceso::pagina_codigo;
use crate::peticion::{ir, Admin};
use crate::vista::{pagina, Seccion};

#[derive(Deserialize)]
pub struct FormUsuario {
    #[serde(default)]
    id: Option<i64>,
    nombre: String,
    #[serde(default)]
    admin: Option<String>,
    #[serde(default)]
    pin: String,
    #[serde(default)]
    pin2: String,
}

pub async fn lista(State(st): State<Arc<Estado>>, Admin(yo): Admin) -> Response {
    let lista = usuarios::listar(&st.pool).await.unwrap_or_default();
    let hay_codigo = usuarios::hay_codigo_recuperacion(&st.pool).await.unwrap_or(false);
    let contenido = html! {
        div.tarjeta {
            h2 style=(if hay_codigo { "color:#22c55e" } else { "color:#f59e0b" }) { "Código de recuperación" }
            p.suave {
                @if hay_codigo {
                    "Hay un código vigente. Si lo has perdido, genera otro: el anterior dejará de valer."
                } @else {
                    "No hay código. Si un administrador olvida su PIN no podrá recuperarlo."
                }
            }
            form method="post" action="/usuarios/codigo"
                data-confirmar=(if hay_codigo { "El código actual dejará de valer. ¿Generar uno nuevo?" } else { "" }) {
                button.ancho.primario[!hay_codigo] { @if hay_codigo { "Generar código nuevo" } @else { "Generar código" } }
            }
        }
        div.tarjeta {
            @for u in &lista {
                a.fila href={ "/usuarios/" (u.id) } style="color:inherit" {
                    span.crece.nombre { (u.nombre) @if u.id == yo.usuario.id { span.suave { "  (tú)" } } }
                    span.insignia.azul[u.es_admin()] { (u.rol.nombre()) }
                }
            }
        }
        a.boton.primario.ancho href="/usuarios/nuevo" { "+ Nuevo usuario" }
        p.suave {
            "Administrador: todo. Empleado: vender, ver e imprimir tickets y dar entrada de mercancía. "
            "Desde fuera de la tienda (Tailscale) solo entran administradores."
        }
    };
    pagina(&st, &yo, Seccion::Usuarios, "Usuarios", contenido).await
}

pub async fn nuevo(State(st): State<Arc<Estado>>, Admin(yo): Admin) -> Response {
    let contenido = formulario(None, &yo.usuario);
    pagina(&st, &yo, Seccion::Usuarios, "Nuevo usuario", contenido).await
}

pub async fn editar(State(st): State<Arc<Estado>>, Admin(yo): Admin, Path(id): Path<i64>) -> Response {
    let Some(u) = usuarios::listar(&st.pool).await.unwrap_or_default().into_iter().find(|u| u.id == id) else {
        return ir("/usuarios");
    };
    let contenido = formulario(Some(&u), &yo.usuario);
    pagina(&st, &yo, Seccion::Usuarios, "Editar usuario", contenido).await
}

fn formulario(u: Option<&Usuario>, yo: &Usuario) -> maud::Markup {
    html! {
        div.tarjeta {
            form method="post" action="/usuarios/guardar" {
                @if let Some(u) = u { input type="hidden" name="id" value=(u.id); }
                label { "Nombre" }
                input name="nombre" required value=(u.map(|u| u.nombre.as_str()).unwrap_or(""));
                label.check {
                    input type="checkbox" name="admin" value="si" checked[u.is_some_and(Usuario::es_admin)];
                    span { "Administrador (acceso a todo)" }
                }
                div.dos {
                    div {
                        label { @if u.is_some() { "PIN nuevo (vacío = no cambiar)" } @else { "PIN (4 a 8 números)" } }
                        input name="pin" type="password" inputmode="numeric" maxlength="8" autocomplete="new-password";
                    }
                    div {
                        label { "Repite el PIN" }
                        input name="pin2" type="password" inputmode="numeric" maxlength="8" autocomplete="new-password";
                    }
                }
                div.botones { button.primario type="submit" { "Guardar" } }
            }
        }
        @if let Some(u) = u.filter(|u| u.id != yo.id) {
            form method="post" action={ "/usuarios/" (u.id) "/baja" }
                data-confirmar={ "¿Dar de baja a " (u.nombre) "? No podrá entrar. Sus ventas se conservan." } {
                button.peligro.ancho { "Dar de baja" }
            }
        }
        div style="margin-top:10px" { a.boton.ancho href="/usuarios" { "← Usuarios" } }
    }
}

pub async fn guardar(State(st): State<Arc<Estado>>, Admin(yo): Admin, Form(f): Form<FormUsuario>) -> Response {
    let volver = f.id.map_or("/usuarios/nuevo".to_string(), |id| format!("/usuarios/{id}"));
    let (pin, pin2) = (f.pin.trim(), f.pin2.trim());
    if pin != pin2 {
        st.avisar(&yo.token, "Los dos PIN no coinciden", true);
        return ir(&volver);
    }
    let rol = if f.admin.is_some() { Rol::Admin } else { Rol::Empleado };
    let r = match f.id {
        None if pin.is_empty() => {
            st.avisar(&yo.token, "Escribe un PIN para el nuevo usuario", true);
            return ir(&volver);
        }
        None => usuarios::crear(&st.pool, &f.nombre, pin, rol).await,
        Some(id) => usuarios::actualizar(&st.pool, id, &f.nombre, rol, (!pin.is_empty()).then_some(pin)).await,
    };
    match r {
        Ok(u) => {
            st.actualizar_usuario(&u);
            st.avisar(&yo.token, format!("Guardado «{}»", u.nombre), false);
            if u.id == yo.usuario.id && !u.es_admin() {
                return ir("/venta");
            }
            ir("/usuarios")
        }
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            ir(&volver)
        }
    }
}

pub async fn baja(State(st): State<Arc<Estado>>, Admin(yo): Admin, Path(id): Path<i64>) -> Response {
    if id == yo.usuario.id {
        st.avisar(&yo.token, "No puedes darte de baja a ti mismo", true);
        return ir("/usuarios");
    }
    match usuarios::desactivar(&st.pool, id).await {
        Ok(()) => {
            st.cerrar_sesiones_de(id);
            st.avisar(&yo.token, "Usuario dado de baja", false);
        }
        Err(e) => st.avisar(&yo.token, e.to_string(), true),
    }
    ir("/usuarios")
}

pub async fn codigo(State(st): State<Arc<Estado>>, Admin(yo): Admin) -> Response {
    match usuarios::generar_codigo_recuperacion(&st.pool, yo.id()).await {
        Ok(c) => pagina_codigo(&c).into_response(),
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            ir("/usuarios")
        }
    }
}
