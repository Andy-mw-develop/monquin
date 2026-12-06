//! Genera el texto del ticket en ancho fijo (impresoras térmicas o A4).

use chrono::{DateTime, Local, Utc};

use crate::dinero::formatear;
use crate::modelos::TicketDetalle;

pub struct OpcionesTicket<'a> {
    pub negocio: &'a str,
    pub moneda: &'a str,
    /// Caracteres por línea: 58 mm ≈ 32, 80 mm ≈ 42-48.
    pub ancho: usize,
}

/// Cómo se imprime cada línea en una impresora térmica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estilo {
    Normal,
    /// Nombre del negocio: centrado, grande y en negrita.
    Titulo,
    /// Total: negrita y doble alto.
    Destacado,
}

pub fn numero_ticket(id: i64) -> String {
    format!("{id:06}")
}

pub fn fecha_local(fecha: &DateTime<Utc>) -> String {
    fecha.with_timezone(&Local).format("%d/%m/%Y %H:%M").to_string()
}

pub fn ancho_valido(ancho: usize) -> usize {
    ancho.clamp(24, 80)
}

/// Líneas del ticket con su estilo. El texto ya viene ajustado al ancho.
pub fn lineas_ticket(d: &TicketDetalle, o: &OpcionesTicket) -> Vec<(Estilo, String)> {
    use Estilo::*;
    let w = ancho_valido(o.ancho);
    let separador = "-".repeat(w);
    let mut v = Vec::new();

    v.push((Titulo, centrar(o.negocio, w)));
    v.push((Normal, centrar("TICKET DE VENTA", w)));
    v.push((Normal, separador.clone()));
    v.push((Normal, entre("Ticket Nº", &numero_ticket(d.ticket.id), w)));
    v.push((Normal, entre("Fecha", &fecha_local(&d.ticket.fecha), w)));
    if let Some(vendedor) = &d.ticket.vendedor {
        v.push((Normal, entre("Le atendió", vendedor, w)));
    }
    if d.ticket.anulado {
        v.push((Destacado, centrar("*** ANULADO ***", w)));
    }
    v.push((Normal, separador.clone()));

    for l in &d.lineas {
        v.push((Normal, recortar(&l.nombre, w)));
        let detalle = format!("  {} x {}", l.cantidad, formatear(l.precio_unit_centimos));
        v.push((Normal, entre(&detalle, &formatear(l.subtotal_centimos), w)));
    }

    v.push((Normal, separador.clone()));
    v.push((Normal, entre("Artículos", &d.ticket.articulos.to_string(), w)));
    v.push((
        Destacado,
        entre("TOTAL", &format!("{} {}", o.moneda, formatear(d.ticket.total_centimos)), w),
    ));
    v.push((Normal, separador));
    v.push((Normal, centrar("¡Gracias por su compra!", w)));
    v
}

/// El ticket como texto plano (vista previa, .txt e impresora normal).
pub fn texto_ticket(d: &TicketDetalle, o: &OpcionesTicket) -> String {
    let mut s = String::new();
    for (_, linea) in lineas_ticket(d, o) {
        s.push_str(&linea);
        s.push('\n');
    }
    s
}

fn largo(t: &str) -> usize {
    t.chars().count()
}

pub(crate) fn recortar(t: &str, w: usize) -> String {
    t.chars().take(w).collect()
}

pub(crate) fn centrar(t: &str, w: usize) -> String {
    let t = recortar(t, w);
    let margen = (w - largo(&t)) / 2;
    format!("{}{}", " ".repeat(margen), t)
}

/// Texto a la izquierda y valor a la derecha, rellenando con espacios.
pub(crate) fn entre(izq: &str, der: &str, w: usize) -> String {
    let der = recortar(der, w);
    let max_izq = w.saturating_sub(largo(&der) + 1);
    let izq = recortar(izq, max_izq);
    let huecos = w - largo(&izq) - largo(&der);
    format!("{izq}{}{der}", " ".repeat(huecos))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modelos::{LineaTicket, Ticket};

    pub(crate) fn ejemplo() -> TicketDetalle {
        TicketDetalle {
            ticket: Ticket {
                id: 7,
                fecha: Utc::now(),
                total_centimos: 1250,
                anulado: false,
                articulos: 3,
                vendedor: Some("Ana".into()),
            },
            lineas: vec![LineaTicket {
                codigo: "1".into(),
                nombre: "Un producto con un nombre larguísimo que no cabe".into(),
                cantidad: 3,
                precio_unit_centimos: 416,
                subtotal_centimos: 1250,
            }],
        }
    }

    #[test]
    fn ticket_respeta_ancho() {
        let txt = texto_ticket(&ejemplo(), &OpcionesTicket { negocio: "MI TIENDA", moneda: "$", ancho: 32 });
        assert!(txt.lines().all(|l| l.chars().count() <= 32));
        assert!(txt.contains("000007"));
        assert!(txt.contains("12,50"));
        assert!(txt.contains("Ana"));
    }
}
