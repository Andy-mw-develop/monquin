//! Alta, edición, búsqueda y stock de productos.

use sqlx::PgPool;

use crate::db::registrar_movimiento;
use crate::modelos::{DatosProducto, Producto};
use crate::{Error, Result};

pub async fn por_id(pool: &PgPool, id: i64) -> Result<Producto> {
    sqlx::query_as::<_, Producto>(
        "SELECT id, codigo, nombre, precio_centimos, stock, activo FROM productos WHERE id = $1 AND activo",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Error::NoEncontrado)
}

/// Busca por código exacto (pensado para el lector de código de barras).
pub async fn por_codigo(pool: &PgPool, codigo: &str) -> Result<Option<Producto>> {
    Ok(sqlx::query_as::<_, Producto>(
        "SELECT id, codigo, nombre, precio_centimos, stock, activo FROM productos WHERE codigo = $1 AND activo",
    )
    .bind(codigo.trim())
    .fetch_optional(pool)
    .await?)
}

/// Busca por fragmento de código o nombre. Texto vacío = todos (por nombre).
pub async fn buscar(pool: &PgPool, texto: &str, limite: i64) -> Result<Vec<Producto>> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Ok(sqlx::query_as::<_, Producto>(
            "SELECT id, codigo, nombre, precio_centimos, stock, activo FROM productos \
             WHERE activo ORDER BY nombre LIMIT $1",
        )
        .bind(limite)
        .fetch_all(pool)
        .await?);
    }
    let escapado = escapar_like(texto);
    Ok(sqlx::query_as::<_, Producto>(
        "SELECT id, codigo, nombre, precio_centimos, stock, activo FROM productos \
         WHERE activo AND (codigo ILIKE $1 OR nombre ILIKE $1) \
         ORDER BY (codigo = $2) DESC, (nombre ILIKE $3) DESC, nombre \
         LIMIT $4",
    )
    .bind(format!("%{escapado}%"))
    .bind(texto)
    .bind(format!("{escapado}%"))
    .bind(limite)
    .fetch_all(pool)
    .await?)
}

pub async fn crear(pool: &PgPool, d: &DatosProducto, usuario: Option<i64>) -> Result<Producto> {
    validar(d)?;
    let mut tx = pool.begin().await?;
    let p = sqlx::query_as::<_, Producto>(
        "INSERT INTO productos (codigo, nombre, precio_centimos, stock) VALUES ($1, $2, $3, $4) \
         RETURNING id, codigo, nombre, precio_centimos, stock, activo",
    )
    .bind(d.codigo.trim())
    .bind(d.nombre.trim())
    .bind(d.precio_centimos)
    .bind(d.stock)
    .fetch_one(&mut *tx)
    .await
    .map_err(codigo_duplicado)?;
    if d.stock > 0 {
        registrar_movimiento(&mut tx, p.id, d.stock, "alta", None, usuario).await?;
    }
    tx.commit().await?;
    Ok(p)
}

/// Modifica un producto. Si cambia el stock se registra como "ajuste" y si
/// cambia el precio queda en el historial de cambios de precio.
pub async fn actualizar(pool: &PgPool, id: i64, d: &DatosProducto, usuario: Option<i64>) -> Result<Producto> {
    validar(d)?;
    let mut tx = pool.begin().await?;
    let (stock_actual, precio_actual): (i32, i64) =
        sqlx::query_as("SELECT stock, precio_centimos FROM productos WHERE id = $1 AND activo FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NoEncontrado)?;
    let p = sqlx::query_as::<_, Producto>(
        "UPDATE productos SET codigo = $2, nombre = $3, precio_centimos = $4, stock = $5, actualizado_en = now() \
         WHERE id = $1 RETURNING id, codigo, nombre, precio_centimos, stock, activo",
    )
    .bind(id)
    .bind(d.codigo.trim())
    .bind(d.nombre.trim())
    .bind(d.precio_centimos)
    .bind(d.stock)
    .fetch_one(&mut *tx)
    .await
    .map_err(codigo_duplicado)?;
    let diferencia = d.stock - stock_actual;
    if diferencia != 0 {
        registrar_movimiento(&mut tx, id, diferencia, "ajuste", None, usuario).await?;
    }
    if d.precio_centimos != precio_actual {
        sqlx::query(
            "INSERT INTO cambios_precio (producto_id, precio_anterior, precio_nuevo, usuario_id) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(precio_actual)
        .bind(d.precio_centimos)
        .bind(usuario)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(p)
}

/// Suma unidades al stock (llegada de mercancía).
pub async fn entrada_stock(pool: &PgPool, id: i64, cantidad: i32, usuario: Option<i64>) -> Result<Producto> {
    if cantidad <= 0 {
        return Err(Error::validacion("La cantidad debe ser mayor que 0"));
    }
    let mut tx = pool.begin().await?;
    let p = sqlx::query_as::<_, Producto>(
        "UPDATE productos SET stock = stock + $2, actualizado_en = now() WHERE id = $1 AND activo \
         RETURNING id, codigo, nombre, precio_centimos, stock, activo",
    )
    .bind(id)
    .bind(cantidad)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::NoEncontrado)?;
    registrar_movimiento(&mut tx, id, cantidad, "entrada", None, usuario).await?;
    tx.commit().await?;
    Ok(p)
}

/// Oculta el producto. Nunca se borra para conservar el historial de tickets.
pub async fn desactivar(pool: &PgPool, id: i64) -> Result<()> {
    let filas = sqlx::query("UPDATE productos SET activo = FALSE, actualizado_en = now() WHERE id = $1 AND activo")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    if filas == 0 {
        return Err(Error::NoEncontrado);
    }
    Ok(())
}

fn validar(d: &DatosProducto) -> Result<()> {
    if d.codigo.trim().is_empty() {
        return Err(Error::validacion("El código es obligatorio"));
    }
    if d.nombre.trim().is_empty() {
        return Err(Error::validacion("El nombre es obligatorio"));
    }
    if d.precio_centimos < 0 {
        return Err(Error::validacion("El precio no puede ser negativo"));
    }
    if d.stock < 0 {
        return Err(Error::validacion("El stock no puede ser negativo"));
    }
    Ok(())
}

fn codigo_duplicado(e: sqlx::Error) -> Error {
    if let Some(db) = e.as_database_error() {
        if db.code().as_deref() == Some("23505") {
            return Error::validacion("Ya existe un producto con ese código");
        }
    }
    Error::Db(e)
}

fn escapar_like(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        if matches!(c, '\\' | '%' | '_') {
            s.push('\\');
        }
        s.push(c);
    }
    s
}
