//! Núcleo de MONQUIN: modelos, acceso a PostgreSQL y reglas de negocio.
//!
//! No depende de ninguna interfaz gráfica: lo usan tanto la app de escritorio
//! como la web para celulares (crates/web).

pub mod config;
pub mod db;
pub mod dinero;
pub mod error;
pub mod escpos;
pub mod exportar;
pub mod impresion;
pub mod impresora;
pub mod informes;
pub mod modelos;
pub mod productos;
pub mod usuarios;
pub mod ventas;

pub use error::{Error, Result};
pub use sqlx::PgPool;
