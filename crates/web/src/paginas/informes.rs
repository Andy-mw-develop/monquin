//! Informes (solo administradores) y descarga del Excel.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use maud::{html, Markup};
use monquin_core::exportar;
use monquin_core::informes::{self, Periodo};
use monquin_core::{impresion, productos};
use serde::Deserialize;

use crate::estado::Estado;
use crate::peticion::{ir, Admin};
use crate::vista::{dinero, pagina, Seccion};

const LIMITE: i64 = 10;

#[derive(Deserialize)]
pub struct Opciones {
    #[serde(default = "treinta_dias")]
    p: i32,
}

fn treinta_dias() -> i32 {
    1
}

pub async fn ver(State(st): State<Arc<Estado>>, Admin(yo): Admin, Query(o): Query<Opciones>) -> Response {
    let p = Periodo::desde_indice(o.p);
    let pool = &st.pool;
    let datos = async {
        let desde = informes::inicio(pool, p).await?;
        Ok::<_, monquin_core::Error>((
            informes::ventas_por_periodo(pool, p).await?,
            informes::resumen(pool, desde).await?,
            informes::mas_vendidos(pool, desde, LIMITE).await?,
            informes::sin_ventas(pool, desde, LIMITE).await?,
            informes::por_vendedor(pool, desde).await?,
            informes::valor_inventario(pool).await?,
            informes::cambios_precio(pool, desde, LIMITE).await?,
        ))
    }
    .await;
    let (serie, r, top, sin, vend, inv, precios) = match datos {
        Ok(d) => d,
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            return ir("/venta");
        }
    };

    let maximo = serie.iter().map(|x| x.total_centimos).max().unwrap_or(0).max(1);
    let medio = if r.tickets > 0 { r.total_centimos / r.tickets } else { 0 };
    let total_vend: i64 = vend.iter().map(|v| v.total_centimos).sum::<i64>().max(1);
    let pestana = |i: i32, texto: &str| html! { a.activo[o.p == i] href={ "/informes?p=" (i) } { (texto) } };

    let contenido = html! {
        div.pestanas {
            (pestana(0, "7 días")) (pestana(1, "30 días")) (pestana(2, "12 sem.")) (pestana(3, "12 meses"))
        }
        div.cuatro style="margin-bottom:12px" {
            div.dato { small { "VENTAS" } b { (dinero(&st, r.total_centimos)) } }
            div.dato { small { "TICKETS" } b { (r.tickets) } }
            div.dato { small { "TICKET MEDIO" } b { (dinero(&st, medio)) } }
            div.dato { small { "ARTÍCULOS" } b { (r.articulos) } }
        }
        @if r.anulados == 1 { p.suave { "1 ticket anulado (no cuenta)." } }
        @if r.anulados > 1 { p.suave { (r.anulados) " tickets anulados (no cuentan)." } }
        div.tarjeta {
            h2 { "Ventas · " (p.nombre().to_lowercase()) }
            div.grafica {
                @for x in &serie {
                    @let alto = (x.total_centimos as f64 * 100.0 / maximo as f64).round();
                    div.cero[x.total_centimos == 0]
                        style={ "height:" (alto) "%" }
                        title={ (p.etiqueta(x.inicio)) ": " (dinero(&st, x.total_centimos)) " · " (x.tickets) " tickets" } {}
                }
            }
            @if let (Some(a), Some(b)) = (serie.first(), serie.last()) {
                div.ejes { span { (p.etiqueta(a.inicio)) } span { (p.etiqueta(b.inicio)) } }
            }
            @if let Some(b) = serie.last() {
                p.suave style="margin:8px 0 0" { "Último: " (p.etiqueta(b.inicio)) " · " b style="color:#7fa6ff" { (dinero(&st, b.total_centimos)) } }
            }
        }
        (lista("Más vendidos", "No hay ventas en este periodo.", top.iter().map(|x| (
            x.nombre.clone(), x.codigo.clone(), format!("{} uds.", x.unidades), dinero(&st, x.importe_centimos),
        ))))
        (lista("Sin ventas (dinero parado)", "Todos los productos se han vendido.", sin.iter().map(|x| (
            x.nombre.clone(),
            match &x.ultima_venta {
                Some(f) => format!("Stock {} · última venta {}", x.stock, impresion::fecha_local(f)),
                None => format!("Stock {} · nunca vendido", x.stock),
            },
            dinero(&st, x.valor_centimos),
            String::new(),
        ))))
        (lista("Por vendedor", "No hay ventas en este periodo.", vend.iter().map(|v| (
            v.nombre.clone(), format!("{} tickets", v.tickets), dinero(&st, v.total_centimos),
            format!("{:.0} %", v.total_centimos as f64 * 100.0 / total_vend as f64),
        ))))
        (lista("Cambios de precio", "No se ha cambiado ningún precio.", precios.iter().map(|c| (
            c.nombre.clone(),
            format!("{} · {}", impresion::fecha_local(&c.fecha), c.usuario.as_deref().unwrap_or("sin usuario")),
            dinero(&st, c.precio_nuevo),
            format!("antes {}", dinero(&st, c.precio_anterior)),
        ))))
        div.tarjeta {
            h2 { "Inventario ahora" }
            div.total { span.suave { "Valor a precio de venta" } b { (dinero(&st, inv.valor_centimos)) } }
            p.suave style="margin:0" {
                (inv.unidades) " unidades · " (inv.productos) " productos · "
                span style="color:#ff6347" { (inv.agotados) " agotados" }
            }
        }
        a.boton.primario.ancho href={ "/informes/excel?p=" (o.p) } { "Descargar Excel" }
    };
    pagina(&st, &yo, Seccion::Informes, "Informes", contenido).await
}

fn lista(titulo: &str, vacio: &str, filas: impl Iterator<Item = (String, String, String, String)>) -> Markup {
    let filas: Vec<_> = filas.collect();
    html! {
        div.tarjeta {
            h2 { (titulo) }
            @if filas.is_empty() { p.suave { (vacio) } }
            @for (t, d, v, e) in &filas {
                div.fila {
                    div.crece { div.nombre { (t) } small.suave { (d) } }
                    div.dcha { b { (v) } @if !e.is_empty() { br; small.suave { (e) } } }
                }
            }
        }
    }
}

pub async fn excel(State(st): State<Arc<Estado>>, Admin(yo): Admin, Query(o): Query<Opciones>) -> Response {
    let p = Periodo::desde_indice(o.p);
    let pool = &st.pool;
    let datos = async {
        let desde = informes::inicio(pool, p).await?;
        Ok::<_, monquin_core::Error>((
            desde,
            informes::resumen(pool, desde).await?,
            informes::ventas_por_periodo(pool, p).await?,
            informes::lineas_vendidas(pool, desde).await?,
            informes::mas_vendidos(pool, desde, 1000).await?,
            informes::sin_ventas(pool, desde, 100_000).await?,
            informes::por_vendedor(pool, desde).await?,
            informes::valor_inventario(pool).await?,
            productos::buscar(pool, "", 100_000).await?,
            informes::cambios_precio(pool, desde, 100_000).await?,
        ))
    }
    .await;
    let (desde, resumen, serie, lineas, top, sin_ventas, vendedores, inventario, productos, precios) = match datos {
        Ok(d) => d,
        Err(e) => {
            st.avisar(&yo.token, e.to_string(), true);
            return ir("/informes");
        }
    };
    let c = st.config();
    let bytes = exportar::generar(&exportar::Datos {
        negocio: &c.negocio,
        moneda: &c.moneda,
        periodo: p,
        desde,
        resumen,
        serie: &serie,
        lineas: &lineas,
        top: &top,
        sin_ventas: &sin_ventas,
        vendedores: &vendedores,
        inventario,
        productos: &productos,
        precios: &precios,
    });
    match bytes {
        Ok(b) => {
            let nombre = format!("Informe MONQUIN {}.xlsx", chrono::Local::now().format("%Y-%m-%d"));
            (
                [
                    (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
                    (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{nombre}\"")),
                ],
                b,
            )
                .into_response()
        }
        Err(e) => {
            st.avisar(&yo.token, format!("No se pudo crear el Excel: {e}"), true);
            ir("/informes")
        }
    }
}
