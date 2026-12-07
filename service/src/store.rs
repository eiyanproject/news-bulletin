//! What the service needs from the database for health and metrics. A trait so
//! tests can fake a down or changing database without Postgres.

use std::time::Duration;

use async_trait::async_trait;
use sqlx::postgres::{PgPool, PgPoolOptions};

/// Every migration shipped in this binary. `/readyz` requires all be applied.
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub const JOB_STATUSES: [&str; 5] = ["queued", "running", "succeeded", "failed", "cancelled"];

#[derive(Debug, Clone, PartialEq)]
pub struct SourceHealth {
    pub source: String,
    /// Unix seconds of the last succeeded job, if any.
    pub last_success: Option<f64>,
    pub consecutive_failures: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobStats {
    /// (status, count) - only statuses that have rows.
    pub by_status: Vec<(String, i64)>,
    pub sources: Vec<SourceHealth>,
}

#[async_trait]
pub trait Store: Send + Sync {
    /// The database answers a trivial query.
    async fn ping(&self) -> Result<(), String>;
    /// Every migration in this build is recorded as applied.
    async fn migrations_current(&self) -> Result<bool, String>;
    async fn job_stats(&self) -> Result<JobStats, String>;
}

pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    /// Lazy: the service starts even if the database is down, and `/readyz`
    /// reports 503 until it is reachable.
    pub fn connect_lazy(url: &str) -> Result<PgStore, String> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(2))
            .connect_lazy(url)
            .map_err(|e| e.to_string())?;
        Ok(PgStore { pool })
    }
}

#[async_trait]
impl Store for PgStore {
    async fn ping(&self) -> Result<(), String> {
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    async fn migrations_current(&self) -> Result<bool, String> {
        let expected: Vec<i64> = MIGRATOR.iter().map(|m| m.version).collect();
        let applied: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM _sqlx_migrations WHERE success AND version = ANY($1)",
        )
        .bind(&expected)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(applied == expected.len() as i64)
    }

    async fn job_stats(&self) -> Result<JobStats, String> {
        let by_status: Vec<(String, i64)> =
            sqlx::query_as("SELECT status, count(*) FROM job GROUP BY status")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| e.to_string())?;
        let rows: Vec<(String, Option<f64>, i64)> = sqlx::query_as(
            "SELECT source, extract(epoch FROM last_success_at)::float8, consecutive_failures \
             FROM source_job_health ORDER BY source",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| e.to_string())?;
        Ok(JobStats {
            by_status,
            sources: rows
                .into_iter()
                .map(|(source, last_success, consecutive_failures)| SourceHealth {
                    source,
                    last_success,
                    consecutive_failures,
                })
                .collect(),
        })
    }
}
