//! Usuarios (empleados) con PIN.
//!
//! El PIN se guarda cifrado con Argon2: ni mirando la base de datos se puede
//! saber. Siempre debe quedar al menos un administrador activo.

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use sqlx::PgPool;

use crate::modelos::{Rol, Usuario};
use crate::{Error, Result};

pub const PIN_MIN: usize = 4;
pub const PIN_MAX: usize = 8;

#[derive(sqlx::FromRow)]
struct Fila {
    id: i64,
    nombre: String,
    rol: String,
}

impl From<Fila> for Usuario {
    fn from(f: Fila) -> Self {
        Usuario { id: f.id, nombre: f.nombre, rol: Rol::desde_texto(&f.rol) }
    }
}

/// ¿Hay algún usuario activo? Si no, hay que crear el primer administrador.
pub async fn hay_usuarios(pool: &PgPool) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios WHERE activo)")
        .fetch_one(pool)
        .await?)
}

/// Usuarios activos: primero administradores, luego por nombre.
pub async fn listar(pool: &PgPool) -> Result<Vec<Usuario>> {
    let filas = sqlx::query_as::<_, Fila>(
        "SELECT id, nombre, rol FROM usuarios WHERE activo ORDER BY (rol = 'admin') DESC, lower(nombre)",
    )
    .fetch_all(pool)
    .await?;
    Ok(filas.into_iter().map(Usuario::from).collect())
}

/// Crea un usuario. El primero que se cree siempre es administrador.
pub async fn crear(pool: &PgPool, nombre: &str, pin: &str, rol: Rol) -> Result<Usuario> {
    let nombre = validar_nombre(nombre)?;
    validar_pin(pin)?;
    let rol = if hay_usuarios(pool).await? { rol } else { Rol::Admin };
    let fila = sqlx::query_as::<_, Fila>(
        "INSERT INTO usuarios (nombre, pin_hash, rol) VALUES ($1, $2, $3) RETURNING id, nombre, rol",
    )
    .bind(nombre)
    .bind(cifrar_pin(pin)?)
    .bind(rol.como_texto())
    .fetch_one(pool)
    .await
    .map_err(nombre_duplicado)?;
    Ok(fila.into())
}

/// Comprueba el PIN. Devuelve el usuario si es correcto y anota el acceso.
pub async fn iniciar_sesion(pool: &PgPool, id: i64, pin: &str) -> Result<Option<Usuario>> {
    let fila: Option<(String, String, String)> =
        sqlx::query_as("SELECT nombre, rol, pin_hash FROM usuarios WHERE id = $1 AND activo")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some((nombre, rol, hash)) = fila else {
        return Err(Error::NoEncontrado);
    };
    if !pin_correcto(pin, &hash) {
        return Ok(None);
    }
    sqlx::query("UPDATE usuarios SET ultimo_acceso = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(Some(Usuario { id, nombre, rol: Rol::desde_texto(&rol) }))
}

/// Cambia nombre y rol; si `pin` no es None, también el PIN.
pub async fn actualizar(pool: &PgPool, id: i64, nombre: &str, rol: Rol, pin: Option<&str>) -> Result<Usuario> {
    let nombre = validar_nombre(nombre)?;
    let hash = match pin {
        Some(p) => {
            validar_pin(p)?;
            Some(cifrar_pin(p)?)
        }
        None => None,
    };
    let mut tx = pool.begin().await?;
    // Bloquea a los administradores para que dos cambios simultáneos no dejen ninguno.
    let admins: Vec<i64> = sqlx::query_scalar("SELECT id FROM usuarios WHERE activo AND rol = 'admin' FOR UPDATE")
        .fetch_all(&mut *tx)
        .await?;
    if rol != Rol::Admin && admins == [id] {
        return Err(Error::validacion("Debe quedar al menos un administrador"));
    }
    let fila = sqlx::query_as::<_, Fila>(
        "UPDATE usuarios SET nombre = $2, rol = $3, pin_hash = COALESCE($4, pin_hash) \
         WHERE id = $1 AND activo RETURNING id, nombre, rol",
    )
    .bind(id)
    .bind(nombre)
    .bind(rol.como_texto())
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(nombre_duplicado)?
    .ok_or(Error::NoEncontrado)?;
    tx.commit().await?;
    Ok(fila.into())
}

/// Da de baja a un usuario. Sus tickets conservan su nombre.
pub async fn desactivar(pool: &PgPool, id: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    let admins: Vec<i64> = sqlx::query_scalar("SELECT id FROM usuarios WHERE activo AND rol = 'admin' FOR UPDATE")
        .fetch_all(&mut *tx)
        .await?;
    if admins == [id] {
        return Err(Error::validacion("No puedes dar de baja al único administrador"));
    }
    let filas = sqlx::query("UPDATE usuarios SET activo = FALSE WHERE id = $1 AND activo")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if filas == 0 {
        return Err(Error::NoEncontrado);
    }
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------- Código de recuperación

/// ¿Hay un código de recuperación vigente?
pub async fn hay_codigo_recuperacion(pool: &PgPool) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM recuperacion)")
        .fetch_one(pool)
        .await?)
}

/// Crea un código de recuperación nuevo (el anterior deja de valer) y lo
/// devuelve para mostrarlo UNA vez. En la base solo queda cifrado.
pub async fn generar_codigo_recuperacion(pool: &PgPool, creado_por: Option<i64>) -> Result<String> {
    let codigo = codigo_aleatorio();
    let hash = cifrar(&normalizar_codigo(&codigo))?;
    sqlx::query(
        "INSERT INTO recuperacion (id, codigo_hash, creado_por) VALUES (1, $1, $2) \
         ON CONFLICT (id) DO UPDATE SET codigo_hash = $1, creado_por = $2, creado_en = now()",
    )
    .bind(hash)
    .bind(creado_por)
    .execute(pool)
    .await?;
    Ok(codigo)
}

/// Pone un PIN nuevo a un administrador usando el código de recuperación.
/// Si el código es correcto, se gasta (hay que generar otro) y devuelve el
/// usuario; si no, devuelve None y no cambia nada.
pub async fn recuperar_pin(pool: &PgPool, admin_id: i64, codigo: &str, nuevo_pin: &str) -> Result<Option<Usuario>> {
    validar_pin(nuevo_pin)?;
    let mut tx = pool.begin().await?;
    let hash: Option<String> = sqlx::query_scalar("SELECT codigo_hash FROM recuperacion WHERE id = 1 FOR UPDATE")
        .fetch_optional(&mut *tx)
        .await?;
    let Some(hash) = hash else {
        return Err(Error::validacion(
            "No hay código de recuperación. Pide a otro administrador que te cambie el PIN.",
        ));
    };
    if !pin_correcto(&normalizar_codigo(codigo), &hash) {
        return Ok(None);
    }
    let fila = sqlx::query_as::<_, Fila>(
        "UPDATE usuarios SET pin_hash = $2, ultimo_acceso = now() \
         WHERE id = $1 AND activo AND rol = 'admin' RETURNING id, nombre, rol",
    )
    .bind(admin_id)
    .bind(cifrar_pin(nuevo_pin)?)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::validacion("El código solo sirve para administradores"))?;
    sqlx::query("DELETE FROM recuperacion WHERE id = 1").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(fila.into()))
}

/// 16 caracteres en grupos de 4 (p. ej. K7QM-3XPA-H9WD-2RTF), sin letras que
/// se confundan (0/O, 1/I/L). Unos 80 bits: imposible de adivinar.
fn codigo_aleatorio() -> String {
    use argon2::password_hash::rand_core::RngCore;
    const ALFABETO: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let letras: Vec<char> = bytes.iter().map(|b| ALFABETO[*b as usize % ALFABETO.len()] as char).collect();
    letras.chunks(4).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// Acepta el código escrito con minúsculas, espacios o sin guiones.
fn normalizar_codigo(codigo: &str) -> String {
    codigo.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn validar_nombre(nombre: &str) -> Result<&str> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err(Error::validacion("El nombre es obligatorio"));
    }
    if nombre.chars().count() > 40 {
        return Err(Error::validacion("El nombre es demasiado largo (máximo 40 letras)"));
    }
    Ok(nombre)
}

pub fn validar_pin(pin: &str) -> Result<()> {
    let largo = pin.chars().count();
    if !pin.chars().all(|c| c.is_ascii_digit()) || !(PIN_MIN..=PIN_MAX).contains(&largo) {
        return Err(Error::validacion(format!("El PIN debe tener de {PIN_MIN} a {PIN_MAX} números")));
    }
    Ok(())
}

fn cifrar_pin(pin: &str) -> Result<String> {
    cifrar(pin)
}

fn cifrar(texto: &str) -> Result<String> {
    let sal = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(texto.as_bytes(), &sal)
        .map(|h| h.to_string())
        .map_err(|e| Error::validacion(format!("No se pudo cifrar: {e}")))
}

fn pin_correcto(pin: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(pin.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

fn nombre_duplicado(e: sqlx::Error) -> Error {
    if let Some(db) = e.as_database_error() {
        if db.code().as_deref() == Some("23505") {
            return Error::validacion("Ya existe un usuario con ese nombre");
        }
    }
    Error::Db(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_valido() {
        assert!(validar_pin("1234").is_ok());
        assert!(validar_pin("12345678").is_ok());
        assert!(validar_pin("123").is_err());
        assert!(validar_pin("123456789").is_err());
        assert!(validar_pin("12a4").is_err());
    }

    #[test]
    fn cifrado_y_verificacion() {
        let h = cifrar_pin("4321").unwrap();
        assert!(!h.contains("4321"));
        assert!(pin_correcto("4321", &h));
        assert!(!pin_correcto("1234", &h));
        assert!(!pin_correcto("4321", "basura"));
    }

    #[test]
    fn codigo_de_recuperacion() {
        let c = codigo_aleatorio();
        assert_eq!(c.len(), 19);
        assert_eq!(c.matches('-').count(), 3);
        assert!(!c.contains(['0', 'O', '1', 'I', 'L']));
        assert_ne!(c, codigo_aleatorio());
        assert_eq!(normalizar_codigo(" k7qm-3xpa h9wd2rtf "), "K7QM3XPAH9WD2RTF");
    }
}
