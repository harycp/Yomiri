//! PostgreSQL adapter for updating Cloudinary cover URLs on `books`.

use sqlx_core::query::query;
use sqlx_postgres::PgPool;
use uuid::Uuid;

use crate::{
    modules::media::ports::MediaStore,
    pkg::{
        database::PgDatabase,
        error::{AppError, AppResult, ErrorReason},
    },
};

#[derive(Clone, Default)]
pub struct PostgresMediaRepository {
    db: PgDatabase,
}

impl PostgresMediaRepository {
    #[must_use]
    pub fn new(db: PgDatabase) -> Self {
        Self { db }
    }

    fn pool(&self) -> AppResult<&PgPool> {
        self.db.pool()
    }
}

impl MediaStore for PostgresMediaRepository {
    async fn update_book_cover(
        &self,
        user_id: Uuid,
        book_id: Uuid,
        cover_url: &str,
        cover_public_id: &str,
    ) -> AppResult<()> {
        let pool = self.pool()?;
        let res = query(
            "UPDATE public.books \
             SET cover_url = $3, cover_public_id = $4, updated_at = now() \
             WHERE id = $1 AND user_id = $2",
        )
        .bind(book_id)
        .bind(user_id)
        .bind(cover_url)
        .bind(cover_public_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::internal(format!("update_book_cover: {e}")))?;

        if res.rows_affected() == 0 {
            return Err(AppError::not_found(
                ErrorReason::NotFound,
                "Buku tidak ditemukan pada pustaka cloud",
            ));
        }
        Ok(())
    }
}
