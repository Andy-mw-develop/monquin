//! Historial de tickets: ver, imprimir (en la impresora de la tienda) y anular.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::Response;
use maud::html;
use monquin_core::escpos::{self, OpcionesEscPos};
use monquin_core::impresion::{self, OpcionesTicket};
use monquin_core::modelos::TicketDetalle;
use monquin_core::{impresora, ventas};

use crate::estado::Estado;
use crate::peticion::{ir, Admin, Yo};
use crate::vista::{dinero, pagina, Seccion};

const LIMITE: i64 = 200;

pub async fn lista(State(st): State<Arc<Estado>>, yo: Yo) -> Response {
    let lista = ventas::listar_tickets(&st.pool, LIMITE).await.unwrap_or_default();
    let contenido = html! {
        div.tarjeta {
            @if lista.is_empty() { p.suave { "Aún no hay ventas registradas." } }
            @for t in &lista {
                a.fila href={ "/tickets/" (t.id) } style="color:inherit" {
                    div.crece {
                        div.nombre { "Nº " (impresion::numero_ticket(t.id)) }
                        small.suave { (impresion::fecha_local(&t.fecha)) " · " (t.vendedor.as_deref().unwrap_or("—")) }
                    }
                    div.dcha {
                        b style=(if t.anulado { "color:#8d9ab5;text-decoration:line-through" } else { "" }) { (dinero(&st, t.total_centimos)) }
                        br;
                        @if t.anulado { span.insignia.mal { "Anulado" } } @else { span.insignia { "Pagado" } }
                    }
                }
            }
        }
    };
    pagina(&st, &yo, Seccion::Tickets, "Tickets", contenido).await
}

pub async fn ver(State(st): State<Arc<Estado>>, yo: Yo, Path(id): Path<i64>) -> Response {
    let d = match ventas::detalle(&st.pool, id).await {
        Ok(d) => d,
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            return ir("/tickets");
        }
    };
    let admin = yo.usuario.es_admin();
    let contenido = html! {
        div.papel { (texto(&st, &d)) }
        div.botones {
            a.boton href="/tickets" { "← Tickets" }
            form method="post" action={ "/tickets/" (id) "/imprimir" } { button.ancho { "Imprimir" } }
        }
        @if !d.ticket.anulado {
            @if admin {
                form method="post" action={ "/tickets/" (id) "/anular" } style="margin-top:10px"
                    data-confirmar="¿Anular el ticket y devolver las unidades al stock?" {
                    button.peligro.ancho { "Anular ticket" }
                }
            } @else {
                p.suave { "Solo un administrador puede anular." }
            }
        }
        div style="margin-top:10px" { a.boton.primario.ancho href="/venta" { "Nueva venta" } }
    };
    let titulo = format!("Ticket Nº {}", impresion::numero_ticket(id));
    pagina(&st, &yo, Seccion::Tickets, &titulo, contenido).await
}

pub async fn imprimir(State(st): State<Arc<Estado>>, yo: Yo, Path(id): Path<i64>) -> Response {
    match ventas::detalle(&st.pool, id).await {
        Ok(d) => {
            let (msg, error) = imprimir_detalle(&st, &d, false);
            st.avisar(&yo.token, msg, error);
        }
        Err(e) => st.avisar(&yo.token, e.to_string(), true),
    }
    ir(&format!("/tickets/{id}"))
}

pub async fn anular(State(st): State<Arc<Estado>>, Admin(yo): Admin, Path(id): Path<i64>) -> Response {
    match ventas::anular(&st.pool, id, yo.id()).await {
        Ok(_) => st.avisar(&yo.token, "Ticket anulado · stock devuelto", false),
        Err(e) => st.avisar(&yo.token, e.to_string(), true),
    }
    ir(&format!("/tickets/{id}"))
}

fn texto(st: &Estado, d: &TicketDetalle) -> String {
    let c = st.config();
    impresion::texto_ticket(d, &OpcionesTicket { negocio: &c.negocio, moneda: &c.moneda, ancho: c.ancho_ticket })
}

/// Guarda el ticket en .txt y lo imprime en la impresora térmica de la tienda.
/// Devuelve el mensaje para el aviso y si es un error.
pub fn imprimir_detalle(st: &Estado, d: &TicketDetalle, abrir_cajon: bool) -> (String, bool) {
    let c = st.config();
    let nombre = format!("ticket-{}", impresion::numero_ticket(d.ticket.id));
    let ruta = c.carpeta_tickets.join(format!("{nombre}.txt"));
    if let Err(e) = std::fs::create_dir_all(&c.carpeta_tickets).and_then(|_| std::fs::write(&ruta, texto(st, d))) {
        return (format!("No se pudo guardar el ticket: {e}"), true);
    }
    if !c.impresion.termica {
        // El servicio de Windows no puede usar la impresora normal (Bloc de notas).
        return ("Ticket guardado. Para imprimir con la impresora normal, hazlo desde el PC.".into(), false);
    }
    let bytes = escpos::ticket(
        d,
        &OpcionesTicket { negocio: &c.negocio, moneda: &c.moneda, ancho: c.ancho_ticket },
        &OpcionesEscPos { codificacion: c.impresion.codificacion, cortar: c.impresion.cortar, abrir_cajon },
    );
    match enviar_termica(st, &bytes, &nombre) {
        Ok(m) => (m, false),
        Err(m) => (m, true),
    }
}

pub fn enviar_termica(st: &Estado, bytes: &[u8], nombre: &str) -> Result<String, String> {
    let c = st.config();
    impresora::enviar(&c.impresion.destino, bytes, &c.carpeta_tickets, nombre)
}
