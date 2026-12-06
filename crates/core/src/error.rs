#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Error de base de datos: {0}")]
    Db(#[from] sqlx::Error),

    #[error("Error al preparar la base de datos: {0}")]
    Migracion(#[from] sqlx::migrate::MigrateError),

    #[error("{0}")]
    Validacion(String),

    #[error("Stock insuficiente de \"{nombre}\" (disponible: {disponible})")]
    StockInsuficiente { nombre: String, disponible: i32 },

    #[error("No encontrado")]
    NoEncontrado,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn validacion(msg: impl Into<String>) -> Self {
        Error::Validacion(msg.into())
    }

    /// Mensaje comprensible para el usuario (sobre todo errores de conexión).
    pub fn explicacion(&self) -> String {
        let Error::Db(e) = self else { return self.to_string() };
        if let Some(db) = e.as_database_error() {
            match db.code().as_deref() {
                Some("28P01") | Some("28000") => return "Usuario o contraseña incorrectos.".into(),
                Some("3D000") => return "La base de datos no existe. Usa «Crear base de datos».".into(),
                Some("42501") => return "El usuario no tiene permisos suficientes.".into(),
                _ => {}
            }
        }
        match e {
            sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut => {
                "No se puede conectar con PostgreSQL. ¿Está instalado y en marcha? Revisa servidor y puerto.".into()
            }
            sqlx::Error::Configuration(_) => "Los datos de conexión no son válidos.".into(),
            _ => self.to_string(),
        }
    }
}
