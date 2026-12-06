//! Plantilla común de todas las páginas: cabecera, aviso, menú inferior,
//! estilos y el poco JavaScript que hace falta.
//!
//! Todo va dentro del HTML (sin archivos aparte ni librerías): cada página pesa
//! unos pocos KB y va rápida en cualquier celular.

use axum::response::{Html, IntoResponse, Response};
use maud::{html, Markup, PreEscaped, DOCTYPE};
use monquin_core::{dinero, ventas};

use crate::estado::Estado;
use crate::peticion::Yo;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Seccion {
    Venta,
    Inventario,
    Tickets,
    Informes,
    Usuarios,
    Ajustes,
}

/// Importe con moneda: «€ 12,50».
pub fn dinero(st: &Estado, centimos: i64) -> String {
    format!("{} {}", st.config.read().expect("config").moneda, dinero::formatear(centimos))
}

/// Página completa para un usuario con sesión.
pub async fn pagina(st: &Estado, yo: &Yo, activa: Seccion, titulo: &str, contenido: Markup) -> Response {
    let hoy = ventas::resumen_hoy(&st.pool).await.ok();
    let aviso = st.tomar_aviso(&yo.token);
    let admin = yo.usuario.es_admin();
    let item = |s: Seccion, url: &str, icono: &str, texto: &str| {
        html! {
            a.item.activo[s == activa] href=(url) { span.ico { (icono) } span { (texto) } }
        }
    };
    let cuerpo = html! {
        header.cab {
            a href="/venta" { img.logo src="/logo.png" alt="MONQUIN"; }
            div.hoy {
                @if let Some(h) = hoy {
                    span.cifra { (dinero(st, h.total_centimos)) }
                    span.suave { " hoy · " (h.tickets) " tickets" }
                }
            }
            form method="post" action="/salir" {
                button.salir title="Salir" { (yo.usuario.nombre) " ⏻" }
            }
        }
        main {
            h1 { (titulo) }
            @if let Some((texto, error)) = aviso {
                div.aviso.error[error] { (texto) }
            }
            (contenido)
        }
        nav.abajo {
            (item(Seccion::Venta, "/venta", "●", "Venta"))
            (item(Seccion::Inventario, "/inventario", "■", "Inventario"))
            (item(Seccion::Tickets, "/tickets", "◆", "Tickets"))
            @if admin {
                (item(Seccion::Informes, "/informes", "▲", "Informes"))
                (item(Seccion::Usuarios, "/usuarios", "●", "Usuarios"))
                (item(Seccion::Ajustes, "/ajustes", "≡", "Ajustes"))
            }
        }
    };
    documento(titulo, cuerpo).into_response()
}

/// Página sin menú (acceso, errores).
pub fn suelta(titulo: &str, contenido: Markup) -> Html<String> {
    documento(
        titulo,
        html! {
            main.suelta {
                div.centro { img.logo-grande src="/logo.png" alt="MONQUIN"; }
                (contenido)
            }
        },
    )
}

pub fn mensaje_suelto(titulo: &str, texto: &str) -> Html<String> {
    suelta(
        titulo,
        html! {
            div.tarjeta {
                h2 { (titulo) }
                p { (texto) }
                a.boton href="/" { "Volver" }
            }
        },
    )
}

fn documento(titulo: &str, cuerpo: Markup) -> Html<String> {
    Html(
        html! {
            (DOCTYPE)
            html lang="es" {
                head {
                    meta charset="utf-8";
                    meta name="viewport" content="width=device-width, initial-scale=1";
                    meta name="theme-color" content="#0b1120";
                    link rel="manifest" href="/manifest.json";
                    link rel="icon" href="/icono.png";
                    link rel="apple-touch-icon" href="/icono.png";
                    title { (titulo) " · MONQUIN" }
                    style { (PreEscaped(CSS)) }
                }
                body {
                    (cuerpo)
                    script { (PreEscaped(JS)) }
                }
            }
        }
        .into_string(),
    )
}

const CSS: &str = r#"
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%}
body{margin:0;background:#0b1120;color:#eef1f7;font:15px/1.4 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;padding-bottom:70px}
a{color:#7fa6ff;text-decoration:none}
h1{font-size:22px;margin:4px 0 12px}
h2{font-size:17px;margin:0 0 8px}
main{max-width:760px;margin:0 auto;padding:12px}
main.suelta{max-width:440px;padding-top:28px}
.centro{text-align:center;margin-bottom:16px}
.logo{height:30px;display:block}
.logo-grande{height:56px}
.cab{position:sticky;top:0;z-index:5;display:flex;align-items:center;gap:10px;padding:8px 12px;background:#111a2e;border-bottom:1px solid #2a3a5c}
.hoy{flex:1;text-align:right;font-size:13px;line-height:1.2}
.cifra{color:#7fa6ff;font-weight:700}
.suave{color:#8d9ab5}
.salir{background:none;border:1px solid #2a3a5c;color:#eef1f7;border-radius:8px;padding:6px 8px;font-size:13px}
.abajo{position:fixed;bottom:0;left:0;right:0;display:flex;background:#111a2e;border-top:1px solid #2a3a5c;z-index:5}
.item{flex:1;display:flex;flex-direction:column;align-items:center;padding:7px 0 8px;font-size:11px;color:#8d9ab5}
.item .ico{font-size:15px;line-height:1.2}
.item.activo{color:#fff;box-shadow:inset 0 3px 0 #c8102e}
.tarjeta{background:#18233b;border:1px solid #2a3a5c;border-radius:12px;padding:12px;margin-bottom:12px}
.aviso{background:#0f2a22;border:1px solid #22c55e;border-radius:10px;padding:10px;margin-bottom:12px}
.aviso.error{background:#3a1a1a;border-color:#ff6347}
input,select{width:100%;font-size:16px;padding:11px;border-radius:10px;border:1px solid #2a3a5c;background:#0b1120;color:#eef1f7}
input:focus,select:focus{outline:2px solid #7fa6ff;border-color:transparent}
label{display:block;font-size:12px;color:#8d9ab5;margin:8px 0 4px;font-weight:600}
.boton,button{display:inline-block;font-size:15px;font-weight:600;padding:11px 14px;border-radius:10px;border:1px solid #2a3a5c;background:#22304d;color:#eef1f7;text-align:center;cursor:pointer}
.primario{background:#c8102e;border-color:#c8102e;color:#fff}
.peligro{background:transparent;border-color:#ff6347;color:#ff6347}
.ancho{width:100%;display:block}
.mini{padding:7px 11px;font-size:14px}
.fila{display:flex;align-items:center;gap:8px;padding:10px 4px;border-bottom:1px solid #22304d}
.fila:last-child{border-bottom:0}
.crece{flex:1;min-width:0}
.nombre{font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.dcha{text-align:right;white-space:nowrap}
.insignia{font-size:11px;font-weight:700;padding:3px 8px;border-radius:10px;background:#22c55e26;color:#22c55e;white-space:nowrap}
.insignia.aviso-i{background:#f59e0b26;color:#f59e0b}
.insignia.mal{background:#ff634726;color:#ff6347}
.insignia.azul{background:#7fa6ff26;color:#7fa6ff}
.total{display:flex;justify-content:space-between;align-items:baseline;margin:10px 0}
.total b{font-size:28px;color:#7fa6ff}
.dos{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.cuatro{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.dato{background:#18233b;border:1px solid #2a3a5c;border-radius:12px;padding:10px}
.dato small{display:block;color:#8d9ab5;font-size:11px;font-weight:700}
.dato b{font-size:20px;color:#7fa6ff}
.botones{display:flex;gap:8px;flex-wrap:wrap;margin-top:10px}
.botones>*{flex:1}
.botones>form{display:flex}
.botones>form>button{flex:1}
.cantidad{display:flex;align-items:center;gap:4px}
.cantidad b{min-width:26px;text-align:center}
.pestanas{display:flex;gap:4px;background:#18233b;border-radius:10px;padding:4px;margin-bottom:12px}
.pestanas a{flex:1;text-align:center;padding:8px 0;border-radius:8px;color:#8d9ab5;font-size:13px;font-weight:600}
.pestanas a.activo{background:#c8102e;color:#fff}
.grafica{display:flex;align-items:flex-end;gap:2px;height:150px;padding-top:6px}
.grafica div{flex:1;background:#c8102e;border-radius:3px 3px 0 0;min-height:2px}
.grafica div.cero{background:#2a3a5c}
.ejes{display:flex;justify-content:space-between;font-size:10px;color:#8d9ab5;margin-top:4px}
.papel{background:#fbfaf5;color:#1b1b1b;border-radius:10px;padding:12px;overflow-x:auto;font:12px/1.35 Consolas,"Courier New",monospace;white-space:pre}
.codigo{font:700 24px Consolas,monospace;text-align:center;padding:14px;border:1px solid #7fa6ff;border-radius:10px;letter-spacing:1px;word-break:break-all}
.check{display:flex;align-items:center;gap:10px;margin:10px 0}
.check input{width:22px;height:22px}
.usuarios{display:flex;flex-direction:column;gap:16px;margin-top:12px}
.usuario{display:flex;align-items:center;gap:12px;min-height:68px;padding:12px 16px;background:#18233b;border:1px solid #2a3a5c;border-radius:14px;color:#eef1f7;font-size:17px}
.usuario:active{border-color:#c8102e;background:#22304d}
.inicial{width:42px;height:42px;flex:none;border-radius:50%;background:#c8102e;color:#fff;font-weight:700;font-size:19px;display:flex;align-items:center;justify-content:center}
.en-linea{display:flex;gap:6px}
.en-linea input{flex:1}
@media(min-width:600px){.cuatro{grid-template-columns:repeat(4,1fr)}}
"#;

/// - Formularios con data-confirmar: piden confirmación.
/// - Botones de envío: se desactivan al pulsar (evita cobrar dos veces).
/// - Campos con data-vivo: buscan mientras se escribe, sin recargar.
const JS: &str = r#"
document.addEventListener('submit',function(e){var f=e.target;var m=f.getAttribute('data-confirmar');if(m&&!confirm(m)){e.preventDefault();return}var b=f.querySelector('button[type=submit],button:not([type])');if(b){setTimeout(function(){b.disabled=true},0)}});
var t;document.querySelectorAll('[data-vivo]').forEach(function(i){i.addEventListener('input',function(){clearTimeout(t);t=setTimeout(function(){fetch(i.getAttribute('data-vivo')+encodeURIComponent(i.value)).then(function(r){return r.text()}).then(function(h){document.getElementById(i.getAttribute('data-destino')).innerHTML=h})},250)})});
"#;
