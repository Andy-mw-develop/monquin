//! Prueba la preparación de una instalación nueva (crear usuario + base de datos).
//! Necesita MONQUIN_TEST_ADMIN_URL (cuenta postgres). Si no está definida, se omite.

use monquin_core::db;
use sqlx::{Connection, PgConnection};

#[tokio::test]
async fn crea_usuario_y_base() {
    let Ok(admin) = std::env::var("MONQUIN_TEST_ADMIN_URL") else {
        eprintln!("MONQUIN_TEST_ADMIN_URL no definida: prueba omitida");
        return;
    };
    let (base, usuario) = ("monquin_prueba_setup", "monquin_prueba_setup");

    // Dos veces: la segunda debe funcionar aunque ya exista todo.
    for clave in ["ClavePrueba1", "ClavePrueba2"] {
        db::crear_base_de_datos(&admin, base, usuario, clave).await.unwrap();
        let url = db::construir_url("localhost", 5432, usuario, clave, base);
        let pool = db::conectar(&url).await.expect("conecta y aplica migraciones");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM productos").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 0);
        pool.close().await;
    }

    // Contraseña incorrecta: mensaje claro
    let mal = db::construir_url("localhost", 5432, usuario, "incorrecta", base);
    let err = db::conectar(&mal).await.unwrap_err();
    assert_eq!(err.explicacion(), "Usuario o contraseña incorrectos.");

    // Limpieza
    let mut c = PgConnection::connect(&admin).await.unwrap();
    for sql in ["DROP DATABASE monquin_prueba_setup WITH (FORCE)", "DROP ROLE monquin_prueba_setup"] {
        sqlx::raw_sql(sql).execute(&mut c).await.unwrap();
    }
}
