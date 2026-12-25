//! Persistence port for book cover Cloudinary metadata (`books.cover_url`, `books.cover_public_id`).

use std::future::Future;

use uuid::Uuid;

use crate::pkg::error::AppResult;

pub trait MediaStore: Send + Sync + Clone + 'static {
    fn update_book_cover(
        &self,
        user_id: Uuid,
        book_id: Uuid,
        cover_url: &str,
        cover_public_id: &str,
    ) -> impl Future<Output = AppResult<()>> + Send;
}
