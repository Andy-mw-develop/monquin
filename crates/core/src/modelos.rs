use chrono::{DateTime, NaiveDate, Utc};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Producto {
    pub id: i64,
    pub codigo: String,
    pub nombre: String,
    pub precio_centimos: i64,
    pub stock: i32,
    pub activo: bool,
}

/// Datos editables de un producto (alta o modificación).
#[derive(Debug, Clone)]
pub struct DatosProducto {
    pub codigo: String,
    pub nombre: String,
    pub precio_centimos: i64,
    pub stock: i32,
}

/// Una línea del carrito al registrar una venta.
#[derive(Debug, Clone, Copy)]
pub struct LineaVenta {
    pub producto_id: i64,
    pub cantidad: i32,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Ticket {
    pub id: i64,
    pub fecha: DateTime<Utc>,
    pub total_centimos: i64,
    pub anulado: bool,
    pub articulos: i64,
    /// Nombre del usuario que hizo la venta (los tickets antiguos no tienen).
    pub vendedor: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LineaTicket {
    pub codigo: String,
    pub nombre: String,
    pub cantidad: i32,
    pub precio_unit_centimos: i64,
    pub subtotal_centimos: i64,
}

#[derive(Debug, Clone)]
pub struct TicketDetalle {
    pub ticket: Ticket,
    pub lineas: Vec<LineaTicket>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ResumenDia {
    pub tickets: i64,
    pub total_centimos: i64,
}

// ------------------------------------------------------------- Usuarios

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rol {
    /// Todo: inventario, anular tickets, informes, usuarios y ajustes.
    Admin,
    /// Vender, ver e imprimir tickets y dar entrada de mercancía.
    Empleado,
}

impl Rol {
    pub fn como_texto(self) -> &'static str {
        match self {
            Rol::Admin => "admin",
            Rol::Empleado => "empleado",
        }
    }

    pub fn desde_texto(t: &str) -> Rol {
        if t == "admin" {
            Rol::Admin
        } else {
            Rol::Empleado
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Rol::Admin => "Administrador",
            Rol::Empleado => "Empleado",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Usuario {
    pub id: i64,
    pub nombre: String,
    pub rol: Rol,
}

impl Usuario {
    pub fn es_admin(&self) -> bool {
        self.rol == Rol::Admin
    }
}

// ------------------------------------------------------------- Informes

/// Un punto de la gráfica de ventas (un día, una semana o un mes).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PuntoVentas {
    pub inicio: NaiveDate,
    pub tickets: i64,
    pub total_centimos: i64,
}

#[derive(Debug, Clone, Copy, Default, sqlx::FromRow)]
pub struct ResumenPeriodo {
    pub tickets: i64,
    pub total_centimos: i64,
    pub articulos: i64,
    pub anulados: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProductoVendido {
    pub codigo: String,
    pub nombre: String,
    pub unidades: i64,
    pub importe_centimos: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProductoSinVentas {
    pub codigo: String,
    pub nombre: String,
    pub stock: i32,
    pub valor_centimos: i64,
    pub ultima_venta: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct VentasVendedor {
    pub nombre: String,
    pub tickets: i64,
    pub total_centimos: i64,
}

#[derive(Debug, Clone, Copy, Default, sqlx::FromRow)]
pub struct ValorInventario {
    pub productos: i64,
    pub unidades: i64,
    /// Stock × precio de venta.
    pub valor_centimos: i64,
    pub agotados: i64,
}

/// Un cambio del precio de venta de un producto.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CambioPrecio {
    pub fecha: DateTime<Utc>,
    pub codigo: String,
    pub nombre: String,
    pub precio_anterior: i64,
    pub precio_nuevo: i64,
    pub usuario: Option<String>,
}

/// Una línea vendida, para exportar el detalle a Excel.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LineaVendida {
    pub ticket_id: i64,
    pub fecha: DateTime<Utc>,
    pub vendedor: Option<String>,
    pub codigo: String,
    pub nombre: String,
    pub cantidad: i32,
    pub precio_unit_centimos: i64,
    pub subtotal_centimos: i64,
    pub anulado: bool,
}
