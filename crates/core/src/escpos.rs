//! Órdenes ESC/POS para impresoras térmicas de tickets (Epson TM-T20,
//! Xprinter, Bixolon, POS-80 y la mayoría de compatibles).
//!
//! Aquí solo se generan los bytes; enviarlos a la impresora (USB por Windows,
//! red o archivo) es cosa de la aplicación.

use crate::impresion::{ancho_valido, lineas_ticket, Estilo, OpcionesTicket};
use crate::modelos::TicketDetalle;

const ESC: u8 = 0x1B;
const GS: u8 = 0x1D;

/// Tabla de caracteres de la impresora. Si salen símbolos raros en las
/// tildes o la ñ, prueba la otra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Codificacion {
    /// PC858 (Latín 1 de DOS con €). Epson y la mayoría de compatibles.
    #[default]
    Pc858,
    /// Windows-1252. Algunas impresoras chinas genéricas.
    Windows1252,
}

impl Codificacion {
    pub fn desde_texto(t: &str) -> Codificacion {
        if t.trim() == "1252" {
            Codificacion::Windows1252
        } else {
            Codificacion::Pc858
        }
    }

    pub fn como_texto(self) -> &'static str {
        match self {
            Codificacion::Pc858 => "858",
            Codificacion::Windows1252 => "1252",
        }
    }

    /// Número de tabla para la orden ESC t (numeración Epson).
    fn tabla(self) -> u8 {
        match self {
            Codificacion::Pc858 => 19,
            Codificacion::Windows1252 => 16,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OpcionesEscPos {
    pub codificacion: Codificacion,
    /// Cortar el papel al final (si la impresora tiene cuchilla).
    pub cortar: bool,
    /// Abrir el cajón portamonedas conectado a la impresora.
    pub abrir_cajon: bool,
}

/// Ticket completo listo para enviar a la impresora.
pub fn ticket(d: &TicketDetalle, o: &OpcionesTicket, e: &OpcionesEscPos) -> Vec<u8> {
    let w = ancho_valido(o.ancho);
    let mut b = inicio(e);
    for (estilo, linea) in lineas_ticket(d, o) {
        match estilo {
            Estilo::Normal => {
                b.extend(codificar(&linea, e.codificacion));
                b.push(b'\n');
            }
            Estilo::Titulo => {
                let texto = linea.trim();
                // Doble ancho solo si cabe; si no, doble alto.
                let tam = if texto.chars().count() * 2 <= w { 0x11 } else { 0x01 };
                b.extend([ESC, b'a', 1, ESC, b'E', 1, GS, b'!', tam]);
                b.extend(codificar(texto, e.codificacion));
                b.extend([b'\n', GS, b'!', 0, ESC, b'E', 0, ESC, b'a', 0]);
            }
            Estilo::Destacado => {
                b.extend([ESC, b'E', 1, GS, b'!', 0x01]);
                b.extend(codificar(&linea, e.codificacion));
                b.extend([b'\n', GS, b'!', 0, ESC, b'E', 0]);
            }
        }
    }
    fin(&mut b, e);
    b
}

/// Página de prueba: comprueba tildes, €, ancho y corte.
pub fn pagina_prueba(negocio: &str, ancho: usize, e: &OpcionesEscPos) -> Vec<u8> {
    let w = ancho_valido(ancho);
    let mut b = inicio(e);
    b.extend([ESC, b'a', 1, ESC, b'E', 1, GS, b'!', 0x11]);
    b.extend(codificar("PRUEBA", e.codificacion));
    b.extend([b'\n', GS, b'!', 0, ESC, b'E', 0]);
    b.extend(codificar(negocio, e.codificacion));
    b.extend([b'\n', ESC, b'a', 0]);
    let regla: String = (0..w).map(|i| char::from(b'0' + ((i + 1) % 10) as u8)).collect();
    for linea in [
        "-".repeat(w),
        format!("Ancho configurado: {w} caracteres"),
        regla,
        "Tildes: áéíóú ÁÉÍÓÚ ü".to_string(),
        "Eñes: ñ Ñ  ¿Signos? ¡Sí!  Nº 1º 2ª".to_string(),
        "Euro: 12,50 €".to_string(),
        "-".repeat(w),
        "Si la regla de números ocupa justo".to_string(),
        "una línea, el ancho es correcto.".to_string(),
    ] {
        b.extend(codificar(&linea, e.codificacion));
        b.push(b'\n');
    }
    fin(&mut b, e);
    b
}

/// Solo abre el cajón portamonedas.
pub fn abrir_cajon() -> Vec<u8> {
    let mut b = vec![ESC, b'@'];
    b.extend(pulso_cajon());
    b
}

fn inicio(e: &OpcionesEscPos) -> Vec<u8> {
    // Reinicia la impresora y elige la tabla de caracteres.
    vec![ESC, b'@', ESC, b't', e.codificacion.tabla()]
}

fn fin(b: &mut Vec<u8>, e: &OpcionesEscPos) {
    // Avanza papel para que el texto pase la cuchilla.
    b.extend([ESC, b'd', 4]);
    if e.cortar {
        b.extend([GS, b'V', 66, 0]); // corte parcial
    }
    if e.abrir_cajon {
        b.extend(pulso_cajon());
    }
}

/// Pulso al conector del cajón (pin 2), 50 ms encendido / 500 ms apagado.
fn pulso_cajon() -> [u8; 5] {
    [ESC, b'p', 0, 25, 250]
}

/// Convierte el texto a la tabla de la impresora. Lo que no existe sale como «?».
pub fn codificar(texto: &str, c: Codificacion) -> Vec<u8> {
    texto
        .chars()
        .map(|ch| match c {
            Codificacion::Pc858 => a_pc858(ch),
            Codificacion::Windows1252 => a_windows1252(ch),
        })
        .collect()
}

fn a_pc858(c: char) -> u8 {
    if c.is_ascii() && !c.is_ascii_control() {
        return c as u8;
    }
    match c {
        'Ç' => 0x80, 'ü' => 0x81, 'é' => 0x82, 'â' => 0x83, 'ä' => 0x84, 'à' => 0x85, 'å' => 0x86,
        'ç' => 0x87, 'ê' => 0x88, 'ë' => 0x89, 'è' => 0x8A, 'ï' => 0x8B, 'î' => 0x8C, 'ì' => 0x8D,
        'Ä' => 0x8E, 'Å' => 0x8F, 'É' => 0x90, 'ô' => 0x93, 'ö' => 0x94, 'ò' => 0x95, 'û' => 0x96,
        'ù' => 0x97, 'Ö' => 0x99, 'Ü' => 0x9A, 'á' => 0xA0, 'í' => 0xA1, 'ó' => 0xA2, 'ú' => 0xA3,
        'ñ' => 0xA4, 'Ñ' => 0xA5, 'ª' => 0xA6, 'º' => 0xA7, '¿' => 0xA8, '¡' => 0xAD, 'Á' => 0xB5,
        'Â' => 0xB6, 'À' => 0xB7, 'È' => 0xD4, '€' => 0xD5, 'Í' => 0xD6, 'Î' => 0xD7, 'Ï' => 0xD8,
        'Ì' => 0xDE, 'Ó' => 0xE0, 'Ô' => 0xE2, 'Ò' => 0xE3, 'Ú' => 0xE9, 'Û' => 0xEA, 'Ù' => 0xEB,
        '°' => 0xF8, '·' => 0xFA, '×' => 0x9E,
        _ => b'?',
    }
}

fn a_windows1252(c: char) -> u8 {
    let n = c as u32;
    if c.is_ascii() && !c.is_ascii_control() {
        return n as u8;
    }
    if c == '€' {
        return 0x80;
    }
    if (0xA0..=0xFF).contains(&n) {
        return n as u8;
    }
    b'?'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impresion::tests::ejemplo;

    fn opciones() -> OpcionesEscPos {
        OpcionesEscPos { codificacion: Codificacion::Pc858, cortar: true, abrir_cajon: true }
    }

    #[test]
    fn caracteres_espanoles() {
        assert_eq!(codificar("Añó€", Codificacion::Pc858), vec![b'A', 0xA4, 0xA2, 0xD5]);
        assert_eq!(codificar("Añó€", Codificacion::Windows1252), vec![b'A', 0xF1, 0xF3, 0x80]);
        assert_eq!(codificar("→", Codificacion::Pc858), vec![b'?']);
    }

    #[test]
    fn ticket_con_corte_y_cajon() {
        let o = OpcionesTicket { negocio: "MONQUIN", moneda: "€", ancho: 42 };
        let b = ticket(&ejemplo(), &o, &opciones());
        assert!(b.starts_with(&[ESC, b'@', ESC, b't', 19]));
        assert!(b.windows(4).any(|v| v == [GS, b'V', 66, 0]), "falta el corte");
        assert!(b.ends_with(&pulso_cajon()), "falta abrir el cajón");
        // El total va con el símbolo del euro en PC858.
        assert!(b.contains(&0xD5));
    }

    #[test]
    fn sin_corte_ni_cajon() {
        let e = OpcionesEscPos { cortar: false, abrir_cajon: false, ..opciones() };
        let o = OpcionesTicket { negocio: "MONQUIN", moneda: "$", ancho: 32 };
        let b = ticket(&ejemplo(), &o, &e);
        assert!(!b.windows(2).any(|v| v == [GS, b'V']));
        assert!(!b.windows(2).any(|v| v == [ESC, b'p']));
    }
}
