//! Configuración de MONQUIN.
//!
//! Programa instalado: C:\ProgramData\MONQUIN\config.env (compartido por todos
//! los usuarios de Windows). En desarrollo también se lee el .env del proyecto,
//! que tiene prioridad.

use std::path::{Path, PathBuf};

use crate::escpos::Codificacion;

#[derive(Clone)]
pub struct Config {
    pub database_url: Option<String>,
    pub negocio: String,
    pub moneda: String,
    pub ancho_ticket: usize,
    pub carpeta_tickets: PathBuf,
    pub impresion: Impresion,
}

/// Cómo se imprimen los tickets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Impresion {
    /// false: impresora normal de Windows (Bloc de notas). true: térmica ESC/POS.
    pub termica: bool,
    /// Dónde está la térmica.
    pub destino: Destino,
    pub codificacion: Codificacion,
    pub cortar: bool,
    pub imprimir_al_cobrar: bool,
    pub abrir_cajon: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destino {
    /// Guarda los bytes en un .bin (para probar sin impresora).
    Archivo,
    /// Impresora de red, normalmente en el puerto 9100.
    Red { ip: String, puerto: u16 },
    /// Impresora instalada en Windows (USB), por su nombre.
    Windows(String),
}

impl Destino {
    /// Texto que se guarda en config.env.
    pub fn como_texto(&self) -> String {
        match self {
            Destino::Archivo => "archivo".into(),
            Destino::Red { ip, puerto } => format!("red:{ip}:{puerto}"),
            Destino::Windows(nombre) => nombre.clone(),
        }
    }

    pub fn desde_texto(t: &str) -> Destino {
        let t = t.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("archivo") {
            return Destino::Archivo;
        }
        if let Some(resto) = t.strip_prefix("red:") {
            let (ip, puerto) = match resto.rsplit_once(':') {
                Some((ip, p)) if p.parse::<u16>().is_ok() => (ip, p.parse().unwrap()),
                _ => (resto, 9100),
            };
            return Destino::Red { ip: ip.trim().to_string(), puerto };
        }
        Destino::Windows(t.to_string())
    }
}

/// C:\ProgramData\MONQUIN
pub fn carpeta_datos() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("MONQUIN")
}

/// Imagen de la marca propia del negocio (logo.png, icono.png) si existe en
/// C:\ProgramData\MONQUIN\marca. Si no, el programa usa la genérica.
pub fn marca_propia(archivo: &str) -> Option<PathBuf> {
    let ruta = carpeta_datos().join("marca").join(archivo);
    ruta.is_file().then_some(ruta)
}

pub fn ruta_config() -> PathBuf {
    carpeta_datos().join("config.env")
}

impl Config {
    pub fn cargar() -> Self {
        // dotenvy no sobrescribe variables ya cargadas: el primero gana.
        if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
            let _ = dotenvy::from_path(dir.join(".env"));
        }
        let _ = dotenvy::dotenv();
        let _ = dotenvy::from_path(ruta_config());

        let var = |nombre: &str| std::env::var(nombre).ok().filter(|v| !v.trim().is_empty());
        let si_no = |nombre: &str, defecto: bool| {
            var(nombre).map_or(defecto, |v| matches!(v.trim().to_lowercase().as_str(), "si" | "sí" | "1" | "true"))
        };

        Config {
            database_url: var("DATABASE_URL"),
            negocio: var("MONQUIN_NEGOCIO").unwrap_or_else(|| "MONQUIN".into()),
            moneda: var("MONQUIN_MONEDA").unwrap_or_else(|| "$".into()),
            ancho_ticket: var("MONQUIN_ANCHO_TICKET")
                .and_then(|v| v.parse().ok())
                .unwrap_or(42),
            carpeta_tickets: var("MONQUIN_CARPETA_TICKETS")
                .map(PathBuf::from)
                .unwrap_or_else(|| carpeta_datos().join("tickets")),
            impresion: Impresion {
                termica: var("MONQUIN_IMPRESORA_MODO").is_some_and(|v| v.trim().eq_ignore_ascii_case("termica")),
                destino: Destino::desde_texto(&var("MONQUIN_IMPRESORA").unwrap_or_default()),
                codificacion: Codificacion::desde_texto(&var("MONQUIN_IMPRESORA_CODIFICACION").unwrap_or_default()),
                cortar: si_no("MONQUIN_CORTAR_PAPEL", true),
                imprimir_al_cobrar: si_no("MONQUIN_IMPRIMIR_AL_COBRAR", false),
                abrir_cajon: si_no("MONQUIN_ABRIR_CAJON", false),
            },
        }
    }

    /// Guarda la configuración en C:\ProgramData\MONQUIN\config.env.
    pub fn guardar(&self) -> std::io::Result<PathBuf> {
        let ruta = ruta_config();
        std::fs::create_dir_all(carpeta_datos())?;
        let i = &self.impresion;
        let si_no = |v: bool| if v { "si" } else { "no" };
        let contenido = format!(
            "# Configuración de MONQUIN (generada por el programa)\r\n\
             DATABASE_URL={}\r\n\
             MONQUIN_NEGOCIO={}\r\n\
             MONQUIN_MONEDA={}\r\n\
             MONQUIN_ANCHO_TICKET={}\r\n\
             \r\n\
             # Impresora de tickets: sistema (impresora normal) o termica (ESC/POS)\r\n\
             MONQUIN_IMPRESORA_MODO={}\r\n\
             # archivo | red:IP:PUERTO | nombre de la impresora en Windows\r\n\
             MONQUIN_IMPRESORA={}\r\n\
             # 858 (Epson y compatibles) o 1252\r\n\
             MONQUIN_IMPRESORA_CODIFICACION={}\r\n\
             MONQUIN_CORTAR_PAPEL={}\r\n\
             MONQUIN_IMPRIMIR_AL_COBRAR={}\r\n\
             MONQUIN_ABRIR_CAJON={}\r\n",
            comillas(self.database_url.as_deref().unwrap_or("")),
            comillas(&self.negocio),
            comillas(&self.moneda),
            self.ancho_ticket,
            if i.termica { "termica" } else { "sistema" },
            comillas(&i.destino.como_texto()),
            i.codificacion.como_texto(),
            si_no(i.cortar),
            si_no(i.imprimir_al_cobrar),
            si_no(i.abrir_cajon),
        );
        std::fs::write(&ruta, contenido)?;
        Ok(ruta)
    }
}

fn comillas(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinos() {
        assert_eq!(Destino::desde_texto(""), Destino::Archivo);
        assert_eq!(
            Destino::desde_texto("red:192.168.1.50"),
            Destino::Red { ip: "192.168.1.50".into(), puerto: 9100 }
        );
        assert_eq!(
            Destino::desde_texto("red:192.168.1.50:9101"),
            Destino::Red { ip: "192.168.1.50".into(), puerto: 9101 }
        );
        assert_eq!(Destino::desde_texto("POS-80"), Destino::Windows("POS-80".into()));
        for d in [Destino::Archivo, Destino::Red { ip: "10.0.0.2".into(), puerto: 9100 }, Destino::Windows("X".into())] {
            assert_eq!(Destino::desde_texto(&d.como_texto()), d);
        }
    }
}
