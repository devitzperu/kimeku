//! `jobs::with_advisory_lock`: un pánico dentro de la tarea no deja el lock asesor tomado
//! en una conexión devuelta al pool. Requiere KIMEKU_TEST_DATABASE_URL.

use kimeku_server::test_support;

const KEY: i64 = 0x4b49_4d45_4b55_0099;

async fn lock_is_free(pool: &sqlx::PgPool) -> bool {
    // Conexión nueva (fuera del pool): ¿puede tomar el lock?
    use sqlx::Connection;
    let opts = pool.connect_options();
    let mut c = sqlx::PgConnection::connect_with(&opts).await.unwrap();
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(KEY)
        .fetch_one(&mut c)
        .await
        .unwrap();
    c.close().await.unwrap();
    got
}

#[tokio::test]
async fn panic_inside_task_releases_the_lock() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let pool = ctx.state.pool.clone();
    let r = kimeku_server::jobs::with_advisory_lock(&pool, KEY, async |_conn| {
        panic!("fallo de prueba");
    })
    .await;
    let err = r.expect_err("el pánico se devuelve como error");
    assert!(err.to_string().contains("fallo de prueba"), "{err}");
    assert!(lock_is_free(&pool).await, "el lock quedó tomado");

    // Caso normal: se ejecuta y libera.
    let ran = kimeku_server::jobs::with_advisory_lock(&pool, KEY, async |conn| {
        sqlx::query("SELECT 1").execute(conn).await?;
        Ok(())
    })
    .await
    .unwrap();
    assert!(ran);
    assert!(lock_is_free(&pool).await);
}
