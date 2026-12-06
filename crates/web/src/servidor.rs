//! Rutas de la web y arranque del servidor.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use monquin_core::config::{carpeta_datos, Config};
use monquin_core::db;

use crate::estado::Estado;
use crate::paginas::{acceso, ajustes, informes, inventario, tickets, usuarios, venta};
use crate::peticion::ir;

pub const PUERTO_POR_DEFECTO: u16 = 8090;

pub fn puerto() -> u16 {
    std::env::var("MONQUIN_WEB_PUERTO").ok().and_then(|p| p.parse().ok()).unwrap_or(PUERTO_POR_DEFECTO)
}

pub fn rutas(st: Arc<Estado>) -> Router {
    Router::new()
        .route("/", get(|| async { ir("/venta") }))
        // Acceso
        .route("/acceso", get(acceso::inicio))
        .route("/acceso/{id}", get(acceso::pin_form).post(acceso::entrar))
        .route("/acceso/{id}/recuperar", get(acceso::recuperar_form).post(acceso::recuperar))
        .route("/primer-admin", post(acceso::primer_admin))
        .route("/salir", post(acceso::salir))
        // Venta
        .route("/venta", get(venta::ver))
        .route("/venta/resultados", get(venta::resultados))
        .route("/venta/agregar", post(venta::agregar))
        .route("/venta/codigo", post(venta::por_codigo))
        .route("/venta/linea/{i}/{accion}", post(venta::linea))
        .route("/venta/vaciar", post(venta::vaciar))
        .route("/venta/cobrar", post(venta::cobrar))
        // Inventario
        .route("/inventario", get(inventario::lista))
        .route("/inventario/lista", get(inventario::lista_parcial))
        .route("/inventario/nuevo", get(inventario::nuevo))
        .route("/inventario/guardar", post(inventario::guardar))
        .route("/inventario/{id}", get(inventario::ficha))
        .route("/inventario/{id}/stock", post(inventario::entrada))
        .route("/inventario/{id}/baja", post(inventario::baja))
        // Tickets
        .route("/tickets", get(tickets::lista))
        .route("/tickets/{id}", get(tickets::ver))
        .route("/tickets/{id}/imprimir", post(tickets::imprimir))
        .route("/tickets/{id}/anular", post(tickets::anular))
        // Administración
        .route("/informes", get(informes::ver))
        .route("/informes/excel", get(informes::excel))
        .route("/usuarios", get(usuarios::lista))
        .route("/usuarios/nuevo", get(usuarios::nuevo))
        .route("/usuarios/guardar", post(usuarios::guardar))
        .route("/usuarios/codigo", post(usuarios::codigo))
        .route("/usuarios/{id}", get(usuarios::editar))
        .route("/usuarios/{id}/baja", post(usuarios::baja))
        .route("/ajustes", get(ajustes::ver).post(ajustes::guardar))
        .route("/ajustes/prueba", post(ajustes::prueba))
        .route("/ajustes/cajon", post(ajustes::cajon))
        // Archivos
        .route("/logo.png", get(|| async { png(imagen("logo.png", LOGO)) }))
        .route("/icono.png", get(|| async { png(imagen("icono.png", ICONO)) }))
        .route("/manifest.json", get(|| async { ([(header::CONTENT_TYPE, "application/manifest+json")], MANIFEST) }))
        .with_state(st)
}

const LOGO: &[u8] = include_bytes!("../../desktop/ui/logo.png");
const ICONO: &[u8] = include_bytes!("../../desktop/ui/icono.png");
const MANIFEST: &str = r##"{"name":"MONQUIN","short_name":"MONQUIN","start_url":"/venta","display":"standalone","background_color":"#0b1120","theme_color":"#0b1120","icons":[{"src":"/icono.png","sizes":"256x256","type":"image/png"}]}"##;

/// Logo o icono propio del negocio (C:\ProgramData\MONQUIN\marca) o el genérico.
/// Se lee una vez y se guarda en memoria.
fn imagen(archivo: &'static str, generico: &'static [u8]) -> &'static [u8] {
    static LOGO_PROPIO: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static ICONO_PROPIO: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let celda = if archivo == "logo.png" { &LOGO_PROPIO } else { &ICONO_PROPIO };
    celda
        .get_or_init(|| monquin_core::config::marca_propia(archivo).and_then(|r| std::fs::read(r).ok()))
        .as_deref()
        .unwrap_or(generico)
}

fn png(bytes: &'static [u8]) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=86400")], bytes)
}

/// Conecta a la base de datos (reintenta mientras PostgreSQL arranca) y
/// atiende hasta que `parada` termine.
pub async fn arrancar(parada: impl Future<Output = ()> + Send + 'static) -> Result<(), String> {
    let config = Config::cargar();
    let url = config
        .database_url
        .clone()
        .ok_or("No hay configuración de base de datos. Abre MONQUIN en el PC una vez para configurarla.")?;

    // Al encender el PC, PostgreSQL puede tardar en estar listo.
    let mut intentos = 0;
    let pool = loop {
        match db::conectar(&url).await {
            Ok(p) => break p,
            Err(e) if intentos < 60 => {
                intentos += 1;
                if intentos == 1 {
                    registrar(&format!("Esperando a PostgreSQL: {}", e.explicacion()));
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(e) => return Err(e.explicacion()),
        }
    };

    let st = Arc::new(Estado::new(pool, config));
    let direccion = SocketAddr::from(([0, 0, 0, 0], puerto()));
    let oyente = tokio::net::TcpListener::bind(direccion)
        .await
        .map_err(|e| format!("No se pudo abrir el puerto {}: {e}", direccion.port()))?;
    registrar(&format!("MONQUIN web escuchando en el puerto {}", direccion.port()));
    // Al parar se dejan terminar las peticiones en curso, pero sin esperar a
    // los celulares que dejan la conexión abierta: como mucho 5 segundos.
    let (aviso, parado) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        parada.await;
        let _ = aviso.send(true);
    });
    let mut senal = parado.clone();
    let mut limite = parado;
    let servidor = axum::serve(oyente, rutas(st).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async move {
            let _ = senal.wait_for(|p| *p).await;
        });
    tokio::select! {
        r = servidor => r.map_err(|e| e.to_string()),
        _ = async {
            let _ = limite.wait_for(|p| *p).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        } => {
            registrar("MONQUIN web parado (había conexiones abiertas)");
            Ok(())
        }
    }
}

/// Anota mensajes en C:\ProgramData\MONQUIN\web.log (el servicio no tiene consola).
pub fn registrar(texto: &str) {
    use std::io::Write;
    let linea = format!("{} {texto}\r\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    eprint!("{linea}");
    let ruta = carpeta_datos().join("web.log");
    // Si el registro crece mucho, se empieza de nuevo.
    if std::fs::metadata(&ruta).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&ruta);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(ruta) {
        let _ = f.write_all(linea.as_bytes());
    }
}
