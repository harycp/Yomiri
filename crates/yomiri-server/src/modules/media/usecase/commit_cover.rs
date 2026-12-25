//! Pure usecase persisting uploaded cover URL & public ID for a user's book.

use uuid::Uuid;

use crate::{
    domain::{auth::ActionStatusResponse, media::CommitCoverInput},
    modules::media::ports::MediaStore,
    pkg::error::{AppError, AppResult, FieldViolation},
};

pub async fn execute<M: MediaStore>(
    store: &M,
    user_id: Uuid,
    input: CommitCoverInput,
) -> AppResult<ActionStatusResponse> {
    let url = input.cover_url.trim();
    let public_id = input.cover_public_id.trim();
    let mut violations = Vec::new();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        violations.push(FieldViolation::new(
            "coverUrl",
            "URL sampul harus berupa tautan HTTP/HTTPS yang valid",
        ));
    }
    if public_id.is_empty() {
        violations.push(FieldViolation::new(
            "coverPublicId",
            "Public ID sampul wajib disertakan",
        ));
    }
    if !violations.is_empty() {
        return Err(AppError::validation(violations));
    }

    store
        .update_book_cover(user_id, input.book_id, url, public_id)
        .await?;

    Ok(ActionStatusResponse { ok: true })
}
