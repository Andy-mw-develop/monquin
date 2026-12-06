//! Envío de órdenes ESC/POS a la impresora térmica.
//!
//! - Impresora USB instalada en Windows: se manda en modo RAW (sin pasar por
//!   el controlador gráfico), como hacen los programas de TPV.
//! - Impresora de red: conexión directa al puerto 9100.
//! - Archivo: guarda un .bin en la carpeta de tickets, para probar sin impresora.

use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::Destino;

/// Envía los bytes. Devuelve una frase para el aviso de la interfaz.
pub fn enviar(destino: &Destino, bytes: &[u8], carpeta: &Path, nombre_archivo: &str) -> Result<String, String> {
    match destino {
        Destino::Archivo => {
            let ruta: PathBuf = carpeta.join(format!("{nombre_archivo}.bin"));
            std::fs::create_dir_all(carpeta)
                .and_then(|_| std::fs::write(&ruta, bytes))
                .map_err(|e| format!("No se pudo guardar {}: {e}", ruta.display()))?;
            Ok(format!("Sin impresora: guardado en {}", ruta.display()))
        }
        Destino::Red { ip, puerto } => {
            let direccion = (ip.as_str(), *puerto)
                .to_socket_addrs()
                .ok()
                .and_then(|mut d| d.next())
                .ok_or_else(|| format!("Dirección de impresora no válida: {ip}"))?;
            let mut s = TcpStream::connect_timeout(&direccion, Duration::from_secs(3))
                .map_err(|e| format!("No responde la impresora {ip}:{puerto} ({e})"))?;
            s.set_write_timeout(Some(Duration::from_secs(5))).ok();
            s.write_all(bytes)
                .and_then(|_| s.flush())
                .map_err(|e| format!("Error al enviar a la impresora: {e}"))?;
            Ok("Enviado a la impresora".into())
        }
        Destino::Windows(nombre) => {
            enviar_raw(nombre, bytes)?;
            Ok("Enviado a la impresora".into())
        }
    }
}

/// Impresoras instaladas en Windows (la predeterminada primero).
pub fn listar() -> Vec<String> {
    #[cfg(windows)]
    {
        windows::listar()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn enviar_raw(nombre: &str, bytes: &[u8]) -> Result<(), String> {
    windows::enviar_raw(nombre, bytes)
}

#[cfg(not(windows))]
fn enviar_raw(_nombre: &str, _bytes: &[u8]) -> Result<(), String> {
    Err("La impresión directa solo funciona en Windows".into())
}

#[cfg(windows)]
mod windows {
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Graphics::Printing::{
        ClosePrinter, EndDocPrinter, EndPagePrinter, EnumPrintersW, GetDefaultPrinterW, OpenPrinterW,
        StartDocPrinterW, StartPagePrinter, WritePrinter, DOC_INFO_1W, PRINTER_ENUM_CONNECTIONS,
        PRINTER_ENUM_LOCAL, PRINTER_INFO_4W,
    };

    fn ancho(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn desde_ancho(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    /// Cierra la impresora al salir, pase lo que pase.
    struct Impresora(HANDLE);
    impl Drop for Impresora {
        fn drop(&mut self) {
            unsafe { ClosePrinter(self.0) };
        }
    }

    pub fn enviar_raw(nombre: &str, bytes: &[u8]) -> Result<(), String> {
        let nombre_w = ancho(nombre);
        let mut documento = ancho("Ticket MONQUIN");
        let mut tipo = ancho("RAW");
        unsafe {
            let mut h: HANDLE = null_mut();
            if OpenPrinterW(nombre_w.as_ptr(), &mut h, null()) == 0 {
                return Err(format!("No se encuentra la impresora «{nombre}»"));
            }
            let impresora = Impresora(h);
            let info = DOC_INFO_1W {
                pDocName: documento.as_mut_ptr(),
                pOutputFile: null_mut(),
                pDatatype: tipo.as_mut_ptr(),
            };
            if StartDocPrinterW(impresora.0, 1, &info) == 0 {
                return Err(format!("La impresora «{nombre}» no acepta el trabajo"));
            }
            let mut escrito = 0u32;
            let ok = StartPagePrinter(impresora.0) != 0
                && WritePrinter(impresora.0, bytes.as_ptr().cast(), bytes.len() as u32, &mut escrito) != 0;
            EndPagePrinter(impresora.0);
            EndDocPrinter(impresora.0);
            if !ok || escrito as usize != bytes.len() {
                return Err(format!("Error al enviar a «{nombre}»"));
            }
        }
        Ok(())
    }

    pub fn listar() -> Vec<String> {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let mut nombres = Vec::new();
        unsafe {
            let (mut necesario, mut cuantas) = (0u32, 0u32);
            EnumPrintersW(flags, null(), 4, null_mut(), 0, &mut necesario, &mut cuantas);
            if necesario > 0 {
                // Buffer alineado para las estructuras PRINTER_INFO_4W.
                let mut buf = vec![0u64; (necesario as usize).div_ceil(8)];
                if EnumPrintersW(flags, null(), 4, buf.as_mut_ptr().cast(), necesario, &mut necesario, &mut cuantas) != 0 {
                    let infos = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, cuantas as usize);
                    nombres = infos.iter().map(|i| desde_ancho(i.pPrinterName)).collect();
                }
            }
            let mut largo = 0u32;
            GetDefaultPrinterW(null_mut(), &mut largo);
            if largo > 0 {
                let mut b = vec![0u16; largo as usize];
                if GetDefaultPrinterW(b.as_mut_ptr(), &mut largo) != 0 {
                    let pred = desde_ancho(b.as_ptr());
                    if let Some(i) = nombres.iter().position(|n| *n == pred) {
                        let p = nombres.remove(i);
                        nombres.insert(0, p);
                    }
                }
            }
        }
        nombres.retain(|n| !n.is_empty());
        nombres
    }
}
