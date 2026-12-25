//! Lazy PostgreSQL connection pool wrapper with safe unconfigured handling.

use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use sqlx_core::query::query;
use sqlx_postgres::{PgPool, PgPoolOptions};

use crate::pkg::error::{AppError, AppResult, ErrorReason};

#[derive(Clone, Default)]
pub struct PgDatabase {
    pool: Option<PgPool>,
}

impl PgDatabase {
    pub fn from_optional_url(database_url: Option<&SecretString>) -> AppResult<Self> {
        let Some(url) = database_url else {
            return Ok(Self { pool: None });
        };
        let trimmed = url.expose_secret().trim();
        if trimmed.is_empty() {
            return Ok(Self { pool: None });
        }

        let pool = PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(Duration::from_secs(5))
            .connect_lazy(trimmed)
            .map_err(|err| {
                AppError::internal(format!("Konfigurasi URL PostgreSQL tidak valid: {err}"))
            })?;

        Ok(Self { pool: Some(pool) })
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.pool.is_some()
    }

    pub fn pool(&self) -> AppResult<&PgPool> {
        self.pool.as_ref().ok_or_else(|| {
            AppError::service_unavailable(
                ErrorReason::ServiceUnavailable,
                "Database PostgreSQL belum dikonfigurasi pada server",
            )
        })
    }

    pub async fn ping(&self) -> bool {
        let Some(pool) = &self.pool else {
            return false;
        };
        query("SELECT 1").execute(pool).await.is_ok()
    }
}
