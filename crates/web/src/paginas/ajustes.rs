//! Ajustes del negocio y de la impresora (solo administradores).
//!
//! Se guardan en C:\ProgramData\MONQUIN\config.env, el mismo archivo que usa
//! el programa de escritorio (que los lee al abrirse).

use std::sync::Arc;

use axum::extract::State;
use axum::response::Response;
use axum::Form;
use maud::html;
use monquin_core::config::{Destino, Impresion};
use monquin_core::escpos::{self, Codificacion, OpcionesEscPos};
use monquin_core::impresora;
use serde::Deserialize;

use crate::estado::Estado;
use crate::peticion::{ir, Admin};
use crate::vista::{pagina, Seccion};

#[derive(Deserialize)]
pub struct FormAjustes {
    negocio: String,
    moneda: String,
    ancho: String,
    #[serde(default)]
    termica: Option<String>,
    #[serde(default)]
    destino: String,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    codificacion: String,
    #[serde(default)]
    cortar: Option<String>,
    #[serde(default)]
    cajon: Option<String>,
    #[serde(default)]
    al_cobrar: Option<String>,
}

pub async fn ver(State(st): State<Arc<Estado>>, Admin(yo): Admin) -> Response {
    let c = st.config();
    let i = &c.impresion;
    let impresoras = impresora::listar();
    let (destino, ip) = match &i.destino {
        Destino::Archivo => ("archivo".to_string(), String::new()),
        Destino::Red { ip, puerto } => ("red".to_string(), if *puerto == 9100 { ip.clone() } else { format!("{ip}:{puerto}") }),
        Destino::Windows(n) => (format!("w:{n}"), String::new()),
    };
    let mut opciones: Vec<(String, String)> = vec![
        ("archivo".into(), "Sin impresora (archivo de prueba)".into()),
        ("red".into(), "Impresora de red (IP)".into()),
    ];
    opciones.extend(impresoras.iter().map(|n| (format!("w:{n}"), format!("USB/Windows: {n}"))));
    if destino.starts_with("w:") && !opciones.iter().any(|(v, _)| *v == destino) {
        opciones.push((destino.clone(), format!("USB/Windows: {} (no conectada)", &destino[2..])));
    }

    let contenido = html! {
        form method="post" action="/ajustes" {
            div.tarjeta {
                h2 { "Negocio" }
                label { "Nombre del negocio" }
                input name="negocio" required value=(c.negocio);
                div.dos {
                    div { label { "Moneda" } input name="moneda" value=(c.moneda); }
                    div { label { "Caracteres por línea" } input name="ancho" type="number" min="24" max="80" value=(c.ancho_ticket); }
                }
                p.suave { "58 mm ≈ 32 caracteres · 80 mm ≈ 42–48." }
            }
            div.tarjeta {
                h2 { "Impresora de tickets" }
                label.check { input type="checkbox" name="termica" value="si" checked[i.termica]; span { "Impresora térmica (ESC/POS)" } }
                label { "Dónde está la impresora térmica" }
                select name="destino" {
                    @for (v, t) in &opciones { option value=(v) selected[*v == destino] { (t) } }
                }
                label { "IP (solo impresora de red)" }
                input name="ip" value=(ip) placeholder="Ej. 192.168.1.50" inputmode="decimal";
                label { "Tabla de caracteres" }
                select name="codificacion" {
                    option value="858" selected[i.codificacion == Codificacion::Pc858] { "PC858 (Epson y compatibles)" }
                    option value="1252" selected[i.codificacion == Codificacion::Windows1252] { "Windows-1252" }
                }
                label.check { input type="checkbox" name="cortar" value="si" checked[i.cortar]; span { "Cortar el papel al terminar" } }
                label.check { input type="checkbox" name="cajon" value="si" checked[i.abrir_cajon]; span { "Abrir el cajón portamonedas al cobrar" } }
                label.check { input type="checkbox" name="al_cobrar" value="si" checked[i.imprimir_al_cobrar]; span { "Imprimir el ticket automáticamente al cobrar" } }
                div.botones {
                    button type="submit" formaction="/ajustes/prueba" { "Página de prueba" }
                    button type="submit" formaction="/ajustes/cajon" { "Abrir cajón" }
                }
                p.suave { "Los botones de prueba usan lo que hay en pantalla, sin guardar." }
            }
            button.primario.ancho type="submit" { "Guardar ajustes" }
        }
    };
    pagina(&st, &yo, Seccion::Ajustes, "Ajustes", contenido).await
}

/// Convierte el formulario en configuración, o explica qué falla.
fn leer(f: &FormAjustes) -> Result<(String, String, usize, Impresion), String> {
    let negocio = f.negocio.trim().to_string();
    if negocio.is_empty() {
        return Err("Escribe el nombre del negocio".into());
    }
    let ancho: usize = match f.ancho.trim().parse() {
        Ok(n) if (24..=80).contains(&n) => n,
        _ => return Err("Los caracteres por línea deben ser un número entre 24 y 80".into()),
    };
    let destino = match f.destino.as_str() {
        "red" => {
            let ip = f.ip.trim();
            if ip.is_empty() {
                return Err("Escribe la IP de la impresora de red".into());
            }
            Destino::desde_texto(&format!("red:{ip}"))
        }
        d if d.starts_with("w:") => Destino::Windows(d[2..].to_string()),
        _ => Destino::Archivo,
    };
    Ok((
        negocio,
        f.moneda.trim().to_string(),
        ancho,
        Impresion {
            termica: f.termica.is_some(),
            destino,
            codificacion: Codificacion::desde_texto(&f.codificacion),
            cortar: f.cortar.is_some(),
            imprimir_al_cobrar: f.al_cobrar.is_some(),
            abrir_cajon: f.cajon.is_some(),
        },
    ))
}

pub async fn guardar(State(st): State<Arc<Estado>>, Admin(yo): Admin, Form(f): Form<FormAjustes>) -> Response {
    let (negocio, moneda, ancho, impresion) = match leer(&f) {
        Ok(v) => v,
        Err(m) => {
            st.avisar(&yo.token, m, true);
            return ir("/ajustes");
        }
    };
    let r = {
        let mut c = st.config.write().expect("config");
        c.negocio = negocio;
        c.moneda = moneda;
        c.ancho_ticket = ancho;
        c.impresion = impresion;
        c.guardar()
    };
    match r {
        Ok(_) => st.avisar(&yo.token, "Ajustes guardados. El programa del PC los verá al volver a abrirlo.", false),
        Err(e) => st.avisar(&yo.token, format!("No se pudieron guardar los ajustes: {e}"), true),
    }
    ir("/ajustes")
}

pub async fn prueba(State(st): State<Arc<Estado>>, Admin(yo): Admin, Form(f): Form<FormAjustes>) -> Response {
    match leer(&f) {
        Ok((negocio, _, ancho, i)) if i.termica => {
            let o = OpcionesEscPos { codificacion: i.codificacion, cortar: i.cortar, abrir_cajon: false };
            let c = st.config();
            let r = impresora::enviar(&i.destino, &escpos::pagina_prueba(&negocio, ancho, &o), &c.carpeta_tickets, "prueba-impresora");
            match r {
                Ok(m) => st.avisar(&yo.token, m, false),
                Err(m) => st.avisar(&yo.token, m, true),
            }
        }
        Ok(_) => st.avisar(&yo.token, "La página de prueba de la impresora normal se imprime desde el PC.", true),
        Err(m) => st.avisar(&yo.token, m, true),
    }
    ir("/ajustes")
}

pub async fn cajon(State(st): State<Arc<Estado>>, Admin(yo): Admin, Form(f): Form<FormAjustes>) -> Response {
    match leer(&f) {
        Ok((_, _, _, i)) if i.termica => {
            let c = st.config();
            match impresora::enviar(&i.destino, &escpos::abrir_cajon(), &c.carpeta_tickets, "abrir-cajon") {
                Ok(m) => st.avisar(&yo.token, m, false),
                Err(m) => st.avisar(&yo.token, m, true),
            }
        }
        Ok(_) => st.avisar(&yo.token, "El cajón se abre a través de la impresora térmica: actívala primero", true),
        Err(m) => st.avisar(&yo.token, m, true),
    }
    ir("/ajustes")
}
