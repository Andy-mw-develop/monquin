//! Exporta los informes a un libro de Excel (.xlsx) para la gestoría.
//!
//! Hojas: Resumen (con gráfica), Ventas por periodo, Detalle de ventas,
//! Más vendidos, Sin ventas, Por vendedor, Inventario y Cambios de precio.

use std::path::Path;

use chrono::{DateTime, Local, Utc};
use crate::informes::Periodo;
use crate::modelos::{
    CambioPrecio, LineaVendida, Producto, ProductoSinVentas, ProductoVendido, PuntoVentas, ResumenPeriodo, ValorInventario,
    VentasVendedor,
};
use rust_xlsxwriter::{Chart, ChartType, Color, Format, FormatAlign, Workbook, Worksheet, XlsxError};

pub struct Datos<'a> {
    pub negocio: &'a str,
    pub moneda: &'a str,
    pub periodo: Periodo,
    pub desde: DateTime<Utc>,
    pub resumen: ResumenPeriodo,
    pub serie: &'a [PuntoVentas],
    pub lineas: &'a [LineaVendida],
    pub top: &'a [ProductoVendido],
    pub sin_ventas: &'a [ProductoSinVentas],
    pub vendedores: &'a [VentasVendedor],
    pub inventario: ValorInventario,
    pub productos: &'a [Producto],
    pub precios: &'a [CambioPrecio],
}

struct Formatos {
    titulo: Format,
    cabecera: Format,
    dinero: Format,
    fecha: Format,
    fecha_hora: Format,
    negrita: Format,
}

fn euros(centimos: i64) -> f64 {
    centimos as f64 / 100.0
}

fn local(f: &DateTime<Utc>) -> chrono::NaiveDateTime {
    f.with_timezone(&Local).naive_local()
}

/// Guarda el libro en un archivo.
pub fn guardar(ruta: &Path, d: &Datos) -> Result<(), XlsxError> {
    libro(d)?.save(ruta)
}

/// El libro en memoria (para descargarlo desde el celular).
pub fn generar(d: &Datos) -> Result<Vec<u8>, XlsxError> {
    libro(d)?.save_to_buffer()
}

fn libro(d: &Datos) -> Result<Workbook, XlsxError> {
    let mut libro = Workbook::new();
    let formato_dinero = format!("#,##0.00 \"{}\"", d.moneda.replace('"', ""));
    let f = Formatos {
        titulo: Format::new().set_bold().set_font_size(16),
        cabecera: Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x1D2A4A))
            .set_align(FormatAlign::Center),
        dinero: Format::new().set_num_format(&formato_dinero),
        fecha: Format::new().set_num_format("dd/mm/yyyy"),
        fecha_hora: Format::new().set_num_format("dd/mm/yyyy hh:mm"),
        negrita: Format::new().set_bold(),
    };

    hoja_resumen(&mut libro, d, &f)?;
    hoja_serie(&mut libro, d, &f)?;
    hoja_detalle(&mut libro, d, &f)?;
    hoja_top(&mut libro, d, &f)?;
    hoja_sin_ventas(&mut libro, d, &f)?;
    hoja_vendedores(&mut libro, d, &f)?;
    hoja_inventario(&mut libro, d, &f)?;
    hoja_precios(&mut libro, d, &f)?;

    Ok(libro)
}

fn cabeceras(h: &mut Worksheet, fila: u32, textos: &[(&str, f64)], f: &Formatos) -> Result<(), XlsxError> {
    for (col, (texto, ancho)) in textos.iter().enumerate() {
        h.write_string_with_format(fila, col as u16, *texto, &f.cabecera)?;
        h.set_column_width(col as u16, *ancho)?;
    }
    h.set_freeze_panes(fila + 1, 0)?;
    Ok(())
}

fn hoja_resumen(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Resumen")?;
    h.set_column_width(0, 30)?;
    h.set_column_width(1, 18)?;
    h.write_string_with_format(0, 0, format!("{} · Informe de ventas", d.negocio), &f.titulo)?;
    h.write_string(1, 0, d.periodo.nombre())?;
    h.write_string(2, 0, "Desde")?;
    h.write_datetime_with_format(2, 1, local(&d.desde), &f.fecha)?;
    h.write_string(3, 0, "Generado")?;
    h.write_datetime_with_format(3, 1, Local::now().naive_local(), &f.fecha_hora)?;

    let r = &d.resumen;
    let medio = if r.tickets > 0 { r.total_centimos / r.tickets } else { 0 };
    let filas: [(&str, Option<i64>, Option<i64>); 8] = [
        ("Ventas", Some(r.total_centimos), None),
        ("Tickets", None, Some(r.tickets)),
        ("Ticket medio", Some(medio), None),
        ("Artículos vendidos", None, Some(r.articulos)),
        ("Tickets anulados", None, Some(r.anulados)),
        ("Valor del inventario (precio de venta)", Some(d.inventario.valor_centimos), None),
        ("Unidades en stock", None, Some(d.inventario.unidades)),
        ("Productos agotados", None, Some(d.inventario.agotados)),
    ];
    for (i, (texto, dinero, numero)) in filas.iter().enumerate() {
        let fila = 5 + i as u32;
        h.write_string_with_format(fila, 0, *texto, &f.negrita)?;
        if let Some(c) = dinero {
            h.write_number_with_format(fila, 1, euros(*c), &f.dinero)?;
        }
        if let Some(n) = numero {
            h.write_number(fila, 1, *n as f64)?;
        }
    }

    // Gráfica de barras con los datos de la hoja «Ventas por periodo».
    if !d.serie.is_empty() {
        let ultima = d.serie.len() as u32;
        let mut g = Chart::new(ChartType::Column);
        g.title().set_name(&format!("Ventas · {}", d.periodo.nombre()));
        g.add_series()
            .set_name("Ventas")
            .set_categories(("Ventas por periodo", 1, 0, ultima, 0))
            .set_values(("Ventas por periodo", 1, 2, ultima, 2));
        g.legend().set_hidden();
        g.set_width(720).set_height(340);
        h.insert_chart(14, 0, &g)?;
    }
    Ok(())
}

fn hoja_serie(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Ventas por periodo")?;
    cabeceras(h, 0, &[("Inicio", 14.0), ("Tickets", 10.0), ("Ventas", 16.0)], f)?;
    for (i, p) in d.serie.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_datetime_with_format(fila, 0, p.inicio, &f.fecha)?;
        h.write_number(fila, 1, p.tickets as f64)?;
        h.write_number_with_format(fila, 2, euros(p.total_centimos), &f.dinero)?;
    }
    Ok(())
}

fn hoja_detalle(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Detalle de ventas")?;
    cabeceras(
        h,
        0,
        &[
            ("Ticket", 9.0),
            ("Fecha", 17.0),
            ("Vendedor", 16.0),
            ("Código", 16.0),
            ("Producto", 40.0),
            ("Cantidad", 10.0),
            ("Precio", 12.0),
            ("Subtotal", 13.0),
            ("Estado", 10.0),
        ],
        f,
    )?;
    for (i, l) in d.lineas.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_number(fila, 0, l.ticket_id as f64)?;
        h.write_datetime_with_format(fila, 1, local(&l.fecha), &f.fecha_hora)?;
        h.write_string(fila, 2, l.vendedor.as_deref().unwrap_or(""))?;
        h.write_string(fila, 3, &l.codigo)?;
        h.write_string(fila, 4, &l.nombre)?;
        h.write_number(fila, 5, l.cantidad as f64)?;
        h.write_number_with_format(fila, 6, euros(l.precio_unit_centimos), &f.dinero)?;
        h.write_number_with_format(fila, 7, euros(l.subtotal_centimos), &f.dinero)?;
        h.write_string(fila, 8, if l.anulado { "Anulado" } else { "Pagado" })?;
    }
    if !d.lineas.is_empty() {
        h.autofilter(0, 0, d.lineas.len() as u32, 8)?;
    }
    Ok(())
}

fn hoja_top(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Más vendidos")?;
    cabeceras(h, 0, &[("Código", 16.0), ("Producto", 40.0), ("Unidades", 11.0), ("Importe", 14.0)], f)?;
    for (i, p) in d.top.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_string(fila, 0, &p.codigo)?;
        h.write_string(fila, 1, &p.nombre)?;
        h.write_number(fila, 2, p.unidades as f64)?;
        h.write_number_with_format(fila, 3, euros(p.importe_centimos), &f.dinero)?;
    }
    Ok(())
}

fn hoja_sin_ventas(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Sin ventas")?;
    cabeceras(
        h,
        0,
        &[("Código", 16.0), ("Producto", 40.0), ("Stock", 9.0), ("Valor en stock", 15.0), ("Última venta", 14.0)],
        f,
    )?;
    for (i, p) in d.sin_ventas.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_string(fila, 0, &p.codigo)?;
        h.write_string(fila, 1, &p.nombre)?;
        h.write_number(fila, 2, p.stock as f64)?;
        h.write_number_with_format(fila, 3, euros(p.valor_centimos), &f.dinero)?;
        match &p.ultima_venta {
            Some(fecha) => h.write_datetime_with_format(fila, 4, local(fecha), &f.fecha)?,
            None => h.write_string(fila, 4, "Nunca")?,
        };
    }
    Ok(())
}

fn hoja_vendedores(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Por vendedor")?;
    cabeceras(h, 0, &[("Vendedor", 22.0), ("Tickets", 10.0), ("Ventas", 15.0)], f)?;
    for (i, v) in d.vendedores.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_string(fila, 0, &v.nombre)?;
        h.write_number(fila, 1, v.tickets as f64)?;
        h.write_number_with_format(fila, 2, euros(v.total_centimos), &f.dinero)?;
    }
    Ok(())
}

fn hoja_inventario(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Inventario")?;
    cabeceras(h, 0, &[("Código", 16.0), ("Producto", 40.0), ("Precio", 12.0), ("Stock", 9.0), ("Valor", 14.0)], f)?;
    for (i, p) in d.productos.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_string(fila, 0, &p.codigo)?;
        h.write_string(fila, 1, &p.nombre)?;
        h.write_number_with_format(fila, 2, euros(p.precio_centimos), &f.dinero)?;
        h.write_number(fila, 3, p.stock as f64)?;
        h.write_number_with_format(fila, 4, euros(p.precio_centimos * p.stock as i64), &f.dinero)?;
    }
    if !d.productos.is_empty() {
        h.autofilter(0, 0, d.productos.len() as u32, 4)?;
    }
    Ok(())
}

fn hoja_precios(libro: &mut Workbook, d: &Datos, f: &Formatos) -> Result<(), XlsxError> {
    let h = libro.add_worksheet();
    h.set_name("Cambios de precio")?;
    cabeceras(
        h,
        0,
        &[
            ("Fecha", 17.0),
            ("Código", 16.0),
            ("Producto", 40.0),
            ("Precio anterior", 15.0),
            ("Precio nuevo", 14.0),
            ("Diferencia", 13.0),
            ("Usuario", 16.0),
        ],
        f,
    )?;
    for (i, c) in d.precios.iter().enumerate() {
        let fila = 1 + i as u32;
        h.write_datetime_with_format(fila, 0, local(&c.fecha), &f.fecha_hora)?;
        h.write_string(fila, 1, &c.codigo)?;
        h.write_string(fila, 2, &c.nombre)?;
        h.write_number_with_format(fila, 3, euros(c.precio_anterior), &f.dinero)?;
        h.write_number_with_format(fila, 4, euros(c.precio_nuevo), &f.dinero)?;
        h.write_number_with_format(fila, 5, euros(c.precio_nuevo - c.precio_anterior), &f.dinero)?;
        h.write_string(fila, 6, c.usuario.as_deref().unwrap_or(""))?;
    }
    if !d.precios.is_empty() {
        h.autofilter(0, 0, d.precios.len() as u32, 6)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn genera_un_xlsx() {
        let serie = vec![
            PuntoVentas { inicio: NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), tickets: 0, total_centimos: 0 },
            PuntoVentas { inicio: NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(), tickets: 2, total_centimos: 1250 },
        ];
        let lineas = vec![LineaVendida {
            ticket_id: 1,
            fecha: Utc::now(),
            vendedor: Some("Ana".into()),
            codigo: "1".into(),
            nombre: "Martillo".into(),
            cantidad: 1,
            precio_unit_centimos: 1250,
            subtotal_centimos: 1250,
            anulado: false,
        }];
        let d = Datos {
            negocio: "MONQUIN",
            moneda: "€",
            periodo: Periodo::Dias7,
            desde: Utc::now(),
            resumen: ResumenPeriodo { tickets: 2, total_centimos: 1250, articulos: 1, anulados: 0 },
            serie: &serie,
            lineas: &lineas,
            top: &[],
            sin_ventas: &[],
            vendedores: &[],
            inventario: ValorInventario::default(),
            productos: &[],
            precios: &[CambioPrecio {
                fecha: Utc::now(),
                codigo: "1".into(),
                nombre: "Martillo".into(),
                precio_anterior: 1000,
                precio_nuevo: 1250,
                usuario: Some("Laura".into()),
            }],
        };
        let ruta = std::env::temp_dir().join("monquin-prueba-informe.xlsx");
        guardar(&ruta, &d).unwrap();
        assert!(std::fs::metadata(&ruta).unwrap().len() > 3000);
        let _ = std::fs::remove_file(ruta);
    }
}
