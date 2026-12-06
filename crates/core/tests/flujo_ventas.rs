//! Prueba de punta a punta contra PostgreSQL.
//! Usa MONQUIN_TEST_DATABASE_URL (una BD aparte que se VACÍA). Si no existe, se omite.

use monquin_core::modelos::{DatosProducto, LineaVenta};
use monquin_core::informes::{self, Periodo};
use monquin_core::modelos::Rol;
use monquin_core::{db, productos, usuarios, ventas, Error};

#[tokio::test]
async fn flujo_completo() {
    let _ = dotenvy::from_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env"));
    let Ok(url) = std::env::var("MONQUIN_TEST_DATABASE_URL") else {
        eprintln!("MONQUIN_TEST_DATABASE_URL no definida: prueba omitida");
        return;
    };
    let pool = db::conectar(&url).await.expect("conexión");
    sqlx::query("TRUNCATE cambios_precio, recuperacion, movimientos_stock, ticket_lineas, tickets, productos, usuarios RESTART IDENTITY")
        .execute(&pool)
        .await
        .unwrap();

    let datos = |codigo: &str, nombre: &str, precio: i64, stock: i32| DatosProducto {
        codigo: codigo.into(),
        nombre: nombre.into(),
        precio_centimos: precio,
        stock,
    };
    // La sesión usa la zona horaria del PC, no UTC.
    let zona: String = sqlx::query_scalar("SHOW TimeZone").fetch_one(&pool).await.unwrap();
    assert_eq!(Some(zona), iana_time_zone::get_timezone().ok());

    // Usuarios: el primero siempre es administrador aunque se pida empleado.
    assert!(!usuarios::hay_usuarios(&pool).await.unwrap());
    let laura = usuarios::crear(&pool, "Laura", "1357", Rol::Empleado).await.unwrap();
    assert_eq!(laura.rol, Rol::Admin);
    let ana = usuarios::crear(&pool, "Ana", "5678", Rol::Empleado).await.unwrap();
    assert_eq!(ana.rol, Rol::Empleado);
    assert!(usuarios::crear(&pool, "ana", "1111", Rol::Empleado).await.is_err(), "nombre repetido");
    assert!(usuarios::crear(&pool, "Luis", "12", Rol::Empleado).await.is_err(), "PIN corto");
    assert!(usuarios::iniciar_sesion(&pool, ana.id, "0000").await.unwrap().is_none());
    assert_eq!(usuarios::iniciar_sesion(&pool, ana.id, "5678").await.unwrap().unwrap().nombre, "Ana");
    // No se puede quedar sin administradores.
    assert!(usuarios::desactivar(&pool, laura.id).await.is_err());
    assert!(usuarios::actualizar(&pool, laura.id, "Laura", Rol::Empleado, None).await.is_err());
    usuarios::actualizar(&pool, ana.id, "Ana", Rol::Empleado, Some("9999")).await.unwrap();
    assert!(usuarios::iniciar_sesion(&pool, ana.id, "9999").await.unwrap().is_some());

    // Código de recuperación: de un solo uso y solo para administradores.
    assert!(!usuarios::hay_codigo_recuperacion(&pool).await.unwrap());
    assert!(usuarios::recuperar_pin(&pool, laura.id, "AAAA-BBBB", "4444").await.is_err(), "sin código");
    let viejo = usuarios::generar_codigo_recuperacion(&pool, Some(laura.id)).await.unwrap();
    let codigo = usuarios::generar_codigo_recuperacion(&pool, Some(laura.id)).await.unwrap();
    assert!(usuarios::recuperar_pin(&pool, laura.id, &viejo, "4444").await.unwrap().is_none(), "el anterior ya no vale");
    assert!(usuarios::recuperar_pin(&pool, ana.id, &codigo, "4444").await.is_err(), "Ana no es administradora");
    let escrito = codigo.to_lowercase().replace('-', " ");
    let r = usuarios::recuperar_pin(&pool, laura.id, &escrito, "4444").await.unwrap().unwrap();
    assert_eq!(r.nombre, "Laura");
    assert!(usuarios::iniciar_sesion(&pool, laura.id, "4444").await.unwrap().is_some());
    assert!(!usuarios::hay_codigo_recuperacion(&pool).await.unwrap(), "el código se gasta");
    assert!(usuarios::recuperar_pin(&pool, laura.id, &codigo, "5555").await.is_err());
    usuarios::actualizar(&pool, laura.id, "Laura", Rol::Admin, Some("1357")).await.unwrap();

    let cola = productos::crear(&pool, &datos("750100", "Refresco cola 2L", 150, 10), None).await.unwrap();
    let pan = productos::crear(&pool, &datos("750200", "Pan de molde", 225, 2), None).await.unwrap();

    // Código duplicado
    let dup = productos::crear(&pool, &datos("750100", "Otro", 1, 0), None).await;
    assert!(matches!(dup, Err(Error::Validacion(_))));

    // Búsqueda por código exacto y por fragmento
    assert_eq!(productos::por_codigo(&pool, "750200").await.unwrap().unwrap().id, pan.id);
    assert_eq!(productos::buscar(&pool, "cola", 10).await.unwrap().len(), 1);

    // Venta: 3 colas + 2 panes
    let lineas = [
        LineaVenta { producto_id: cola.id, cantidad: 3 },
        LineaVenta { producto_id: pan.id, cantidad: 2 },
    ];
    let t = ventas::registrar_venta(&pool, &lineas, "pc", Some(ana.id)).await.unwrap();
    assert_eq!(t.ticket.total_centimos, 3 * 150 + 2 * 225);
    assert_eq!(t.ticket.articulos, 5);
    assert_eq!(t.lineas.len(), 2);
    assert_eq!(productos::por_id(&pool, cola.id).await.unwrap().stock, 7);
    assert_eq!(productos::por_id(&pool, pan.id).await.unwrap().stock, 0);

    // Sin stock: la venta entera se rechaza y NADA cambia
    let fallo = ventas::registrar_venta(
        &pool,
        &[
            LineaVenta { producto_id: cola.id, cantidad: 1 },
            LineaVenta { producto_id: pan.id, cantidad: 1 },
        ],
        "pc",
        Some(ana.id),
    )
    .await;
    assert!(matches!(fallo, Err(Error::StockInsuficiente { .. })));
    assert_eq!(productos::por_id(&pool, cola.id).await.unwrap().stock, 7);
    let lista = ventas::listar_tickets(&pool, 10).await.unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].vendedor.as_deref(), Some("Ana"));

    // Informes
    for p in Periodo::TODOS {
        let serie = informes::ventas_por_periodo(&pool, p).await.unwrap();
        assert_eq!(serie.iter().map(|x| x.total_centimos).sum::<i64>(), 900, "{p:?}");
        assert_eq!(serie.last().unwrap().total_centimos, 900, "hoy va en la última barra");
    }
    assert_eq!(informes::ventas_por_periodo(&pool, Periodo::Dias30).await.unwrap().len(), 30);
    let desde = informes::inicio(&pool, Periodo::Dias7).await.unwrap();
    let r = informes::resumen(&pool, desde).await.unwrap();
    assert_eq!((r.tickets, r.total_centimos, r.articulos, r.anulados), (1, 900, 5, 0));
    let top = informes::mas_vendidos(&pool, desde, 10).await.unwrap();
    assert_eq!((top[0].nombre.as_str(), top[0].unidades), ("Refresco cola 2L", 3));
    assert!(informes::sin_ventas(&pool, desde, 10).await.unwrap().is_empty());
    let vend = informes::por_vendedor(&pool, desde).await.unwrap();
    assert_eq!((vend[0].nombre.as_str(), vend[0].total_centimos), ("Ana", 900));
    let inv = informes::valor_inventario(&pool).await.unwrap();
    assert_eq!((inv.productos, inv.unidades, inv.valor_centimos, inv.agotados), (2, 7, 7 * 150, 1));
    assert_eq!(informes::lineas_vendidas(&pool, desde).await.unwrap().len(), 2);

    // Resumen del día
    let r = ventas::resumen_hoy(&pool).await.unwrap();
    assert_eq!((r.tickets, r.total_centimos), (1, 900));

    // Anular devuelve stock y no cuenta en el resumen
    let anulado = ventas::anular(&pool, t.ticket.id, Some(laura.id)).await.unwrap();
    assert!(anulado.ticket.anulado);
    assert_eq!(productos::por_id(&pool, cola.id).await.unwrap().stock, 10);
    assert_eq!(productos::por_id(&pool, pan.id).await.unwrap().stock, 2);
    assert!(ventas::anular(&pool, t.ticket.id, Some(laura.id)).await.is_err());
    assert_eq!(ventas::resumen_hoy(&pool).await.unwrap().tickets, 0);

    // Entrada de stock y ajuste por edición quedan en el historial
    productos::entrada_stock(&pool, pan.id, 5, Some(ana.id)).await.unwrap();
    productos::actualizar(&pool, pan.id, &datos("750200", "Pan de molde", 250, 4), Some(laura.id)).await.unwrap();
    // El cambio de precio (2,25 -> 2,50) queda registrado con quién lo hizo.
    let cambios = informes::cambios_precio(&pool, desde, 10).await.unwrap();
    assert_eq!(cambios.len(), 1);
    assert_eq!((cambios[0].precio_anterior, cambios[0].precio_nuevo), (225, 250));
    assert_eq!(cambios[0].usuario.as_deref(), Some("Laura"));
    // Guardar sin cambiar el precio no añade nada.
    productos::actualizar(&pool, pan.id, &datos("750200", "Pan de molde", 250, 4), Some(laura.id)).await.unwrap();
    assert_eq!(informes::cambios_precio(&pool, desde, 10).await.unwrap().len(), 1);
    let total_movs: i64 =
        sqlx::query_scalar("SELECT COALESCE(SUM(cantidad),0)::BIGINT FROM movimientos_stock WHERE producto_id = $1")
            .bind(pan.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(total_movs, 4, "el historial debe cuadrar con el stock");

    // Baja: deja de aparecer y el código se puede reutilizar
    productos::desactivar(&pool, pan.id).await.unwrap();
    assert!(productos::por_codigo(&pool, "750200").await.unwrap().is_none());
    productos::crear(&pool, &datos("750200", "Pan nuevo", 300, 1), None).await.unwrap();
}
