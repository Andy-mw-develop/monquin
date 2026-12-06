//! Registro de ventas (tickets), historial y anulaciones.

use std::collections::HashMap;

use sqlx::PgPool;

use crate::db::registrar_movimiento;
use crate::modelos::{LineaTicket, LineaVenta, ResumenDia, Ticket, TicketDetalle};
use crate::{Error, Result};

/// Registra una venta y descuenta el stock, todo en UNA transacción:
/// o se guarda todo, o no se guarda nada.
pub async fn registrar_venta(
    pool: &PgPool,
    lineas: &[LineaVenta],
    origen: &str,
    usuario: Option<i64>,
) -> Result<TicketDetalle> {
    // Agrupa líneas repetidas conservando el orden del carrito.
    let mut orden: Vec<(i64, i32)> = Vec::new();
    for l in lineas {
        if l.cantidad <= 0 {
            return Err(Error::validacion("Cantidad no válida"));
        }
        match orden.iter_mut().find(|(id, _)| *id == l.producto_id) {
            Some((_, c)) => *c += l.cantidad,
            None => orden.push((l.producto_id, l.cantidad)),
        }
    }
    if orden.is_empty() {
        return Err(Error::validacion("El ticket está vacío"));
    }

    let mut tx = pool.begin().await?;
    let ticket_id: i64 =
        sqlx::query_scalar("INSERT INTO tickets (origen, usuario_id) VALUES ($1, $2) RETURNING id")
            .bind(origen)
            .bind(usuario)
        .fetch_one(&mut *tx)
        .await?;

    // Descuenta stock en orden de id (evita bloqueos cruzados entre cajas).
    let mut por_id = orden.clone();
    por_id.sort_unstable_by_key(|(id, _)| *id);
    let mut datos: HashMap<i64, (String, String, i64)> = HashMap::new();
    for &(producto_id, cantidad) in &por_id {
        let fila: Option<(String, String, i64)> = sqlx::query_as(
            "UPDATE productos SET stock = stock - $1, actualizado_en = now() \
             WHERE id = $2 AND activo AND stock >= $1 \
             RETURNING codigo, nombre, precio_centimos",
        )
        .bind(cantidad)
        .bind(producto_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(fila) = fila else {
            let info: Option<(String, i32)> =
                sqlx::query_as("SELECT nombre, stock FROM productos WHERE id = $1 AND activo")
                    .bind(producto_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            // Al salir sin commit, la transacción se deshace sola.
            return Err(match info {
                Some((nombre, disponible)) => Error::StockInsuficiente { nombre, disponible },
                None => Error::validacion("Un producto del ticket ya no existe"),
            });
        };
        datos.insert(producto_id, fila);
        registrar_movimiento(&mut tx, producto_id, -cantidad, "venta", Some(ticket_id), usuario).await?;
    }

    let mut total: i64 = 0;
    for &(producto_id, cantidad) in &orden {
        let (codigo, nombre, precio) = &datos[&producto_id];
        let subtotal = precio * cantidad as i64;
        total += subtotal;
        sqlx::query(
            "INSERT INTO ticket_lineas \
             (ticket_id, producto_id, codigo, nombre, cantidad, precio_unit_centimos, subtotal_centimos) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(ticket_id)
        .bind(producto_id)
        .bind(codigo)
        .bind(nombre)
        .bind(cantidad)
        .bind(precio)
        .bind(subtotal)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query("UPDATE tickets SET total_centimos = $1 WHERE id = $2")
        .bind(total)
        .bind(ticket_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    detalle(pool, ticket_id).await
}

pub async fn listar_tickets(pool: &PgPool, limite: i64) -> Result<Vec<Ticket>> {
    Ok(sqlx::query_as::<_, Ticket>(
        "SELECT t.id, t.fecha, t.total_centimos, t.anulado, \
                COALESCE(SUM(l.cantidad), 0)::BIGINT AS articulos, u.nombre AS vendedor \
         FROM tickets t LEFT JOIN ticket_lineas l ON l.ticket_id = t.id \
         LEFT JOIN usuarios u ON u.id = t.usuario_id \
         GROUP BY t.id, u.nombre ORDER BY t.id DESC LIMIT $1",
    )
    .bind(limite)
    .fetch_all(pool)
    .await?)
}

pub async fn detalle(pool: &PgPool, id: i64) -> Result<TicketDetalle> {
    let ticket = sqlx::query_as::<_, Ticket>(
        "SELECT t.id, t.fecha, t.total_centimos, t.anulado, \
                COALESCE((SELECT SUM(cantidad) FROM ticket_lineas WHERE ticket_id = t.id), 0)::BIGINT AS articulos, \
                u.nombre AS vendedor \
         FROM tickets t LEFT JOIN usuarios u ON u.id = t.usuario_id WHERE t.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Error::NoEncontrado)?;
    let lineas = sqlx::query_as::<_, LineaTicket>(
        "SELECT codigo, nombre, cantidad, precio_unit_centimos, subtotal_centimos \
         FROM ticket_lineas WHERE ticket_id = $1 ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(TicketDetalle { ticket, lineas })
}

/// Anula un ticket y devuelve sus unidades al stock.
pub async fn anular(pool: &PgPool, id: i64, usuario: Option<i64>) -> Result<TicketDetalle> {
    let mut tx = pool.begin().await?;
    let marcado: Option<i64> = sqlx::query_scalar(
        "UPDATE tickets SET anulado = TRUE, anulado_en = now(), anulado_por = $2 \
         WHERE id = $1 AND NOT anulado RETURNING id",
    )
    .bind(id)
    .bind(usuario)
    .fetch_optional(&mut *tx)
    .await?;
    if marcado.is_none() {
        return Err(Error::validacion("El ticket no existe o ya está anulado"));
    }
    let lineas: Vec<(Option<i64>, i32)> = sqlx::query_as(
        "SELECT producto_id, cantidad FROM ticket_lineas WHERE ticket_id = $1 ORDER BY producto_id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    for (producto_id, cantidad) in lineas {
        if let Some(pid) = producto_id {
            sqlx::query("UPDATE productos SET stock = stock + $1, actualizado_en = now() WHERE id = $2")
                .bind(cantidad)
                .bind(pid)
                .execute(&mut *tx)
                .await?;
            registrar_movimiento(&mut tx, pid, cantidad, "anulacion", Some(id), usuario).await?;
        }
    }
    tx.commit().await?;
    detalle(pool, id).await
}

/// Total vendido hoy (sin tickets anulados).
pub async fn resumen_hoy(pool: &PgPool) -> Result<ResumenDia> {
    let (tickets, total_centimos): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(total_centimos), 0)::BIGINT FROM tickets \
         WHERE NOT anulado AND fecha >= date_trunc('day', now())",
    )
    .fetch_one(pool)
    .await?;
    Ok(ResumenDia { tickets, total_centimos })
}
