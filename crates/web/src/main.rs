//! MONQUIN web: la versión para celulares, servida desde el PC de la tienda.
//!
//! Uso:
//!   monquin-web                         Arranca en esta ventana (desarrollo).
//!   monquin-web --instalar-servicio     Lo instala como servicio de Windows (arranca con el PC).
//!   monquin-web --desinstalar-servicio  Quita el servicio.
//!   monquin-web --servicio              Lo usa Windows al arrancar el servicio.
//!
//! Desde el celular: http://IP-DEL-PC:8090 (el puerto cambia con MONQUIN_WEB_PUERTO).

mod estado;
mod paginas;
mod peticion;
mod servidor;
#[cfg(windows)]
mod servicio;
mod vista;

fn main() {
    let orden = std::env::args().nth(1).unwrap_or_default();
    let resultado = match orden.as_str() {
        #[cfg(windows)]
        "--servicio" => servicio::ejecutar(),
        #[cfg(windows)]
        "--instalar-servicio" => servicio::instalar(),
        #[cfg(windows)]
        "--desinstalar-servicio" => servicio::desinstalar(),
        "" => en_consola(),
        otra => Err(format!("Orden desconocida: {otra}")),
    };
    if let Err(e) = resultado {
        servidor::registrar(&format!("Error: {e}"));
        std::process::exit(1);
    }
}

fn en_consola() -> Result<(), String> {
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    println!("MONQUIN web en http://localhost:{}  (Ctrl+C para parar)", servidor::puerto());
    rt.block_on(servidor::arrancar(async {
        let _ = tokio::signal::ctrl_c().await;
    }))
}
