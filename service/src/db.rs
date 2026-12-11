//! Postgres pool, startup migrations and the readiness probe.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

/// How long /readyz waits for the database before answering 503.
pub const READY_TIMEOUT: Duration = Duration::from_secs(2);

pub type BoxFut = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// What /readyz asks of the database. A trait so tests can fake it.
pub trait DbCheck: Send + Sync {
    fn check(&self) -> BoxFut;
}

pub struct PoolCheck(pub PgPool);

impl DbCheck for PoolCheck {
    fn check(&self) -> BoxFut {
        let pool = self.0.clone();
        Box::pin(async move {
            sqlx::query("SELECT 1")
                .execute(&pool)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }
}

/// Connect the pool and apply `service/migrations`. Errors never include the URL.
pub async fn connect_and_migrate(database_url: &str) -> Result<PgPool, String> {
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await
        .map_err(|e| format!("connect failed: {e}"))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| format!("migrations failed: {e}"))?;
    Ok(pool)
}
