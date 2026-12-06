//! Informes de ventas e inventario.
//!
//! Los días, semanas y meses se cuentan con la zona horaria de PostgreSQL (la
//! del PC donde está instalado). Las semanas empiezan en lunes. Los tickets
//! anulados no cuentan como venta.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::modelos::{
    CambioPrecio, LineaVendida, ProductoSinVentas, ProductoVendido, PuntoVentas, ResumenPeriodo, ValorInventario,
    VentasVendedor,
};
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Periodo {
    /// Hoy y los 6 días anteriores, por día.
    Dias7,
    /// Hoy y los 29 días anteriores, por día.
    Dias30,
    /// Esta semana y las 11 anteriores, por semana.
    Semanas12,
    /// Este mes y los 11 anteriores, por mes.
    Meses12,
}

impl Periodo {
    pub const TODOS: [Periodo; 4] = [Periodo::Dias7, Periodo::Dias30, Periodo::Semanas12, Periodo::Meses12];

    pub fn desde_indice(i: i32) -> Periodo {
        Self::TODOS.get(i.max(0) as usize).copied().unwrap_or(Periodo::Dias30)
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Periodo::Dias7 => "Últimos 7 días",
            Periodo::Dias30 => "Últimos 30 días",
            Periodo::Semanas12 => "Últimas 12 semanas",
            Periodo::Meses12 => "Últimos 12 meses",
        }
    }

    /// Unidad de PostgreSQL para date_trunc.
    fn unidad(self) -> &'static str {
        match self {
            Periodo::Dias7 | Periodo::Dias30 => "day",
            Periodo::Semanas12 => "week",
            Periodo::Meses12 => "month",
        }
    }

    fn cantidad(self) -> i32 {
        match self {
            Periodo::Dias7 => 7,
            Periodo::Dias30 => 30,
            Periodo::Semanas12 | Periodo::Meses12 => 12,
        }
    }

    /// Texto corto para el eje de la gráfica.
    pub fn etiqueta(self, inicio: chrono::NaiveDate) -> String {
        const MESES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
        use chrono::Datelike;
        match self {
            Periodo::Dias7 | Periodo::Dias30 | Periodo::Semanas12 => inicio.format("%d/%m").to_string(),
            Periodo::Meses12 => format!("{} {}", MESES[inicio.month0() as usize], inicio.format("%y")),
        }
    }
}

/// Momento en que empieza el periodo (p. ej. las 00:00 de hace 29 días).
pub async fn inicio(pool: &PgPool, p: Periodo) -> Result<DateTime<Utc>> {
    Ok(sqlx::query_scalar(
        "SELECT date_trunc($1, now()) - ($2::int - 1) * ('1 ' || $1)::interval",
    )
    .bind(p.unidad())
    .bind(p.cantidad())
    .fetch_one(pool)
    .await?)
}

/// Ventas agrupadas por día, semana o mes. Incluye los huecos sin ventas (a cero).
pub async fn ventas_por_periodo(pool: &PgPool, p: Periodo) -> Result<Vec<PuntoVentas>> {
    Ok(sqlx::query_as::<_, PuntoVentas>(
        "WITH serie AS ( \
             SELECT generate_series( \
                 date_trunc($1, now()) - ($2::int - 1) * ('1 ' || $1)::interval, \
                 date_trunc($1, now()), \
                 ('1 ' || $1)::interval) AS inicio \
         ), agrupado AS ( \
             SELECT date_trunc($1, fecha) AS inicio, COUNT(*) AS tickets, SUM(total_centimos) AS total \
             FROM tickets \
             WHERE NOT anulado AND fecha >= date_trunc($1, now()) - ($2::int - 1) * ('1 ' || $1)::interval \
             GROUP BY 1 \
         ) \
         SELECT s.inicio::date AS inicio, \
                COALESCE(a.tickets, 0)::BIGINT AS tickets, \
                COALESCE(a.total, 0)::BIGINT AS total_centimos \
         FROM serie s LEFT JOIN agrupado a ON a.inicio = s.inicio \
         ORDER BY s.inicio",
    )
    .bind(p.unidad())
    .bind(p.cantidad())
    .fetch_all(pool)
    .await?)
}

pub async fn resumen(pool: &PgPool, desde: DateTime<Utc>) -> Result<ResumenPeriodo> {
    Ok(sqlx::query_as::<_, ResumenPeriodo>(
        "SELECT COUNT(*) FILTER (WHERE NOT anulado)::BIGINT AS tickets, \
                COALESCE(SUM(total_centimos) FILTER (WHERE NOT anulado), 0)::BIGINT AS total_centimos, \
                COALESCE((SELECT SUM(l.cantidad) FROM ticket_lineas l \
                          JOIN tickets t2 ON t2.id = l.ticket_id \
                          WHERE NOT t2.anulado AND t2.fecha >= $1), 0)::BIGINT AS articulos, \
                COUNT(*) FILTER (WHERE anulado)::BIGINT AS anulados \
         FROM tickets WHERE fecha >= $1",
    )
    .bind(desde)
    .fetch_one(pool)
    .await?)
}

/// Productos con más unidades vendidas desde `desde`.
pub async fn mas_vendidos(pool: &PgPool, desde: DateTime<Utc>, limite: i64) -> Result<Vec<ProductoVendido>> {
    Ok(sqlx::query_as::<_, ProductoVendido>(
        "SELECT COALESCE(p.codigo, MIN(l.codigo)) AS codigo, \
                COALESCE(p.nombre, MIN(l.nombre)) AS nombre, \
                SUM(l.cantidad)::BIGINT AS unidades, \
                SUM(l.subtotal_centimos)::BIGINT AS importe_centimos \
         FROM ticket_lineas l \
         JOIN tickets t ON t.id = l.ticket_id AND NOT t.anulado AND t.fecha >= $1 \
         LEFT JOIN productos p ON p.id = l.producto_id \
         GROUP BY l.producto_id, p.codigo, p.nombre \
         ORDER BY unidades DESC, importe_centimos DESC \
         LIMIT $2",
    )
    .bind(desde)
    .bind(limite)
    .fetch_all(pool)
    .await?)
}

/// Productos activos que no se han vendido desde `desde`,
/// primero los que más dinero tienen parado en stock.
pub async fn sin_ventas(pool: &PgPool, desde: DateTime<Utc>, limite: i64) -> Result<Vec<ProductoSinVentas>> {
    Ok(sqlx::query_as::<_, ProductoSinVentas>(
        "SELECT p.codigo, p.nombre, p.stock, \
                (p.precio_centimos * p.stock)::BIGINT AS valor_centimos, \
                (SELECT MAX(t.fecha) FROM ticket_lineas l JOIN tickets t ON t.id = l.ticket_id \
                 WHERE l.producto_id = p.id AND NOT t.anulado) AS ultima_venta \
         FROM productos p \
         WHERE p.activo AND NOT EXISTS ( \
             SELECT 1 FROM ticket_lineas l JOIN tickets t ON t.id = l.ticket_id \
             WHERE l.producto_id = p.id AND NOT t.anulado AND t.fecha >= $1) \
         ORDER BY valor_centimos DESC, p.nombre \
         LIMIT $2",
    )
    .bind(desde)
    .bind(limite)
    .fetch_all(pool)
    .await?)
}

/// Ventas de cada usuario desde `desde`.
pub async fn por_vendedor(pool: &PgPool, desde: DateTime<Utc>) -> Result<Vec<VentasVendedor>> {
    Ok(sqlx::query_as::<_, VentasVendedor>(
        "SELECT COALESCE(u.nombre, 'Sin usuario') AS nombre, \
                COUNT(*)::BIGINT AS tickets, \
                SUM(t.total_centimos)::BIGINT AS total_centimos \
         FROM tickets t LEFT JOIN usuarios u ON u.id = t.usuario_id \
         WHERE NOT t.anulado AND t.fecha >= $1 \
         GROUP BY u.id, u.nombre \
         ORDER BY total_centimos DESC",
    )
    .bind(desde)
    .fetch_all(pool)
    .await?)
}

/// Valor del inventario actual (a precio de venta).
pub async fn valor_inventario(pool: &PgPool) -> Result<ValorInventario> {
    Ok(sqlx::query_as::<_, ValorInventario>(
        "SELECT COUNT(*)::BIGINT AS productos, \
                COALESCE(SUM(stock), 0)::BIGINT AS unidades, \
                COALESCE(SUM(precio_centimos * stock), 0)::BIGINT AS valor_centimos, \
                COUNT(*) FILTER (WHERE stock <= 0)::BIGINT AS agotados \
         FROM productos WHERE activo",
    )
    .fetch_one(pool)
    .await?)
}

/// Todas las líneas vendidas desde `desde` (también las anuladas, marcadas).
pub async fn lineas_vendidas(pool: &PgPool, desde: DateTime<Utc>) -> Result<Vec<LineaVendida>> {
    Ok(sqlx::query_as::<_, LineaVendida>(
        "SELECT t.id AS ticket_id, t.fecha, u.nombre AS vendedor, l.codigo, l.nombre, l.cantidad, \
                l.precio_unit_centimos, l.subtotal_centimos, t.anulado \
         FROM ticket_lineas l \
         JOIN tickets t ON t.id = l.ticket_id \
         LEFT JOIN usuarios u ON u.id = t.usuario_id \
         WHERE t.fecha >= $1 \
         ORDER BY t.id, l.id",
    )
    .bind(desde)
    .fetch_all(pool)
    .await?)
}

/// Cambios de precio desde `desde`, los más recientes primero.
pub async fn cambios_precio(pool: &PgPool, desde: DateTime<Utc>, limite: i64) -> Result<Vec<CambioPrecio>> {
    Ok(sqlx::query_as::<_, CambioPrecio>(
        "SELECT c.fecha, p.codigo, p.nombre, c.precio_anterior, c.precio_nuevo, u.nombre AS usuario \
         FROM cambios_precio c \
         JOIN productos p ON p.id = c.producto_id \
         LEFT JOIN usuarios u ON u.id = c.usuario_id \
         WHERE c.fecha >= $1 \
         ORDER BY c.fecha DESC, c.id DESC \
         LIMIT $2",
    )
    .bind(desde)
    .bind(limite)
    .fetch_all(pool)
    .await?)
}
