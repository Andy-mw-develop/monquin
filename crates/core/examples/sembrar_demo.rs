//! Llena MONQUIN_TEST_DATABASE_URL con datos de ejemplo (para capturas). VACÍA esa base.
use monquin_core::modelos::{DatosProducto, LineaVenta, Rol};
use monquin_core::{db, productos, usuarios, ventas};

#[tokio::main]
async fn main() {
    let url = std::env::var("MONQUIN_TEST_DATABASE_URL").expect("MONQUIN_TEST_DATABASE_URL");
    let pool = db::conectar(&url).await.unwrap();
    sqlx::query("TRUNCATE cambios_precio, recuperacion, movimientos_stock, ticket_lineas, tickets, productos, usuarios RESTART IDENTITY CASCADE")
        .execute(&pool)
        .await
        .unwrap();

    let laura = usuarios::crear(&pool, "Laura", "1357", Rol::Admin).await.unwrap();
    let carlos = usuarios::crear(&pool, "Carlos", "2468", Rol::Empleado).await.unwrap();
    let _ = usuarios::crear(&pool, "Sofía", "8642", Rol::Empleado).await.unwrap();

    let catalogo = [
        ("7701001", "Martillo de uña 16 oz", 1290, 18),
        ("7701002", "Destornillador plano 6\"", 450, 40),
        ("7701003", "Cinta métrica 5 m", 690, 25),
        ("7701004", "Tornillo drywall 1\" (x100)", 380, 60),
        ("7701005", "Bombilla LED 9 W", 320, 80),
        ("7701006", "Cinta aislante negra", 150, 90),
        ("7701007", "Pintura blanca 1 gal", 2450, 12),
        ("7701008", "Brocha 2\"", 280, 35),
        ("7701009", "Candado de seguridad 40 mm", 890, 15),
        ("7701010", "Silicona transparente", 520, 30),
        ("7701011", "Guantes de trabajo", 410, 45),
        ("7701012", "Llave inglesa 10\"", 1150, 10),
        ("7701013", "Pegamento de contacto", 360, 20),
        ("7701014", "Lija de agua #150", 90, 120),
        ("7701015", "Extensión eléctrica 3 m", 980, 0),
        ("7701016", "Taladro percutor 600 W", 5490, 4),
    ];
    let mut ids = Vec::new();
    let mut finales = Vec::new();
    for (codigo, nombre, precio, stock) in catalogo {
        let d = DatosProducto { codigo: codigo.into(), nombre: nombre.into(), precio_centimos: precio, stock: 1000 };
        let id = productos::crear(&pool, &d, Some(laura.id)).await.unwrap().id;
        ids.push(id);
        finales.push((id, stock));
    }

    // Ventas repartidas en los últimos 30 días (generador simple y repetible).
    let mut semilla: u64 = 42;
    let mut azar = |n: u64| {
        semilla = semilla.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (semilla >> 33) % n
    };
    for dia in (0..30).rev() {
        let tickets = 2 + azar(5) + if dia % 7 == 5 { 3 } else { 0 };
        for _ in 0..tickets {
            let mut lineas = Vec::new();
            for _ in 0..1 + azar(3) {
                let i = (azar(14)) as usize; // los dos últimos casi no se venden
                lineas.push(LineaVenta { producto_id: ids[i], cantidad: 1 + azar(2) as i32 });
            }
            let quien = if azar(3) == 0 { laura.id } else { carlos.id };
            let Ok(t) = ventas::registrar_venta(&pool, &lineas, "pc", Some(quien)).await else { continue };
            let minutos = 9 * 60 + azar(9 * 60) as i64;
            sqlx::query("UPDATE tickets SET fecha = date_trunc('day', now()) - make_interval(days => $1) + make_interval(mins => $2) WHERE id = $3")
                .bind(dia as i32)
                .bind(minutos as i32)
                .bind(t.ticket.id)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    // Hoy, unas horas antes de ahora.
    sqlx::query("UPDATE tickets SET fecha = LEAST(fecha, now() - interval '10 minutes')").execute(&pool).await.unwrap();

    // Stock final realista (las ventas salieron de un stock grande).
    for (id, stock) in &finales {
        sqlx::query("UPDATE productos SET stock = $1 WHERE id = $2").bind(stock).bind(id).execute(&pool).await.unwrap();
    }

    // Un cambio de precio y un ticket anulado.
    let p = productos::por_id(&pool, ids[6]).await.unwrap();
    let d = DatosProducto { codigo: p.codigo.clone(), nombre: p.nombre.clone(), precio_centimos: 2590, stock: p.stock };
    productos::actualizar(&pool, ids[6], &d, Some(laura.id)).await.unwrap();
    let ultimo: (i64,) = sqlx::query_as("SELECT id FROM tickets ORDER BY fecha DESC LIMIT 1 OFFSET 3").fetch_one(&pool).await.unwrap();
    ventas::anular(&pool, ultimo.0, Some(laura.id)).await.unwrap();
    println!("Datos de ejemplo listos");
}
