use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool, Postgres, Transaction};

use crate::{Error, Result};

/// Conecta a PostgreSQL y aplica las migraciones pendientes.
///
/// Cada conexión usa la zona horaria de este PC: sqlx la abre en UTC y entonces
/// «hoy», las semanas y los meses de los informes cambiarían a destiempo
/// (en Colombia, a las 7 de la tarde).
pub async fn conectar(url: &str) -> Result<PgPool> {
    let zona = zona_horaria_local();
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .after_connect(move |conn, _meta| {
            let zona = zona.clone();
            Box::pin(async move {
                if let Some(zona) = zona {
                    // Si PostgreSQL no conoce la zona, se sigue con la que tenga.
                    let _ = sqlx::query("SELECT set_config('TimeZone', $1, false)")
                        .bind(zona)
                        .execute(&mut *conn)
                        .await;
                }
                Ok(())
            })
        })
        .connect(url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// Zona horaria del sistema, p. ej. «America/Bogota». MONQUIN_ZONA_HORARIA la cambia.
fn zona_horaria_local() -> Option<String> {
    std::env::var("MONQUIN_ZONA_HORARIA")
        .ok()
        .filter(|z| !z.trim().is_empty())
        .or_else(|| iana_time_zone::get_timezone().ok())
}

/// Datos de conexión separados (para mostrarlos en un formulario).
#[derive(Debug, Clone)]
pub struct DatosConexion {
    pub servidor: String,
    pub puerto: u16,
    pub base: String,
    pub usuario: String,
}

pub fn leer_url(url: &str) -> Option<DatosConexion> {
    let o = PgConnectOptions::from_str(url).ok()?;
    Some(DatosConexion {
        servidor: o.get_host().to_string(),
        puerto: o.get_port(),
        base: o.get_database().unwrap_or_default().to_string(),
        usuario: o.get_username().to_string(),
    })
}

pub fn construir_url(servidor: &str, puerto: u16, usuario: &str, clave: &str, base: &str) -> String {
    format!(
        "postgres://{}:{}@{}:{}/{}",
        codificar(usuario),
        codificar(clave),
        servidor.trim(),
        puerto,
        codificar(base)
    )
}

/// Prepara PostgreSQL en una instalación nueva: crea (o actualiza) el usuario
/// de la aplicación y su base de datos, usando la cuenta de administrador.
pub async fn crear_base_de_datos(url_admin: &str, base: &str, usuario: &str, clave: &str) -> Result<()> {
    for nombre in [base, usuario] {
        if !identificador_valido(nombre) {
            return Err(Error::validacion(format!(
                "«{nombre}» no es un nombre válido: usa minúsculas, números y _"
            )));
        }
    }
    if clave.is_empty() || !clave.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(Error::validacion("Contraseña interna no válida"));
    }

    let mut c = PgConnection::connect(url_admin).await?;
    let existe_rol: Option<i32> = sqlx::query_scalar("SELECT 1 FROM pg_roles WHERE rolname = $1")
        .bind(usuario)
        .fetch_optional(&mut c)
        .await?;
    // Los nombres y la clave ya están validados (solo caracteres seguros).
    let sql_rol = if existe_rol.is_some() {
        format!("ALTER ROLE \"{usuario}\" WITH LOGIN PASSWORD '{clave}'")
    } else {
        format!("CREATE ROLE \"{usuario}\" LOGIN PASSWORD '{clave}'")
    };
    sqlx::raw_sql(&sql_rol).execute(&mut c).await?;

    let existe_base: Option<i32> = sqlx::query_scalar("SELECT 1 FROM pg_database WHERE datname = $1")
        .bind(base)
        .fetch_optional(&mut c)
        .await?;
    if existe_base.is_none() {
        let sql_base =
            format!("CREATE DATABASE \"{base}\" OWNER \"{usuario}\" ENCODING 'UTF8' TEMPLATE template0");
        sqlx::raw_sql(&sql_base).execute(&mut c).await?;
    }
    c.close().await?;
    Ok(())
}

fn identificador_valido(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && s.len() <= 63
}

/// Codificación para URL (usuario/clave pueden tener caracteres especiales).
fn codificar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Registra un movimiento en el historial de stock (dentro de una transacción).
/// `usuario_id` es quién lo hizo (None en operaciones sin sesión, p. ej. tests).
pub(crate) async fn registrar_movimiento(
    tx: &mut Transaction<'_, Postgres>,
    producto_id: i64,
    cantidad: i32,
    motivo: &str,
    ticket_id: Option<i64>,
    usuario_id: Option<i64>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO movimientos_stock (producto_id, cantidad, motivo, ticket_id, usuario_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(producto_id)
    .bind(cantidad)
    .bind(motivo)
    .bind(ticket_id)
    .bind(usuario_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_ida_y_vuelta() {
        let url = construir_url("localhost", 5433, "monquin", "a b@c:d/é", "monquin");
        let d = leer_url(&url).unwrap();
        assert_eq!((d.servidor.as_str(), d.puerto, d.usuario.as_str(), d.base.as_str()), ("localhost", 5433, "monquin", "monquin"));
        let o = PgConnectOptions::from_str(&url).unwrap();
        assert_eq!(o.get_username(), "monquin");
    }

    #[test]
    fn identificadores() {
        assert!(identificador_valido("monquin"));
        assert!(identificador_valido("mi_tienda2"));
        assert!(!identificador_valido("Monquin"));
        assert!(!identificador_valido("x\";DROP"));
        assert!(!identificador_valido("1abc"));
    }
}
