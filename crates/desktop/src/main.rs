// En modo release no se abre la consola negra detrás de la ventana.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod configuracion;
mod controlador;

// Compartidos con la web para celulares (están en el núcleo).
use monquin_core::{config, exportar, impresora};

slint::include_modules!();

use std::rc::Rc;

use slint::ComponentHandle;

fn main() -> Result<(), slint::PlatformError> {
    let config = config::Config::cargar();

    // Renderizado por software: ~3 veces menos RAM que OpenGL, ideal para PCs modestos.
    // Se puede cambiar en la configuración con SLINT_BACKEND=winit (usa la tarjeta gráfica).
    if std::env::var_os("SLINT_BACKEND").is_none() {
        std::env::set_var("SLINT_BACKEND", "winit-software");
    }

    let rt = Rc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("no se pudo iniciar el runtime"),
    );

    let conexion = match &config.database_url {
        Some(url) => rt
            .block_on(monquin_core::db::conectar(url))
            .map_err(|e| e.explicacion()),
        None => Err(String::new()),
    };

    match conexion {
        Ok(pool) => controlador::crear(rt, pool, config)?.run(),
        // Sin configuración o sin conexión: ventana de configuración.
        Err(detalle) => configuracion::crear(rt, config, detalle)?.run(),
    }
}
