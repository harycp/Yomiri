//! Axum HTTP routes for `/api/v1/media/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::{
        auth::ActionStatusResponse,
        media::{CommitCoverInput, SignCoverUploadInput, UploadSignatureResponse},
    },
    modules::media::usecase::{commit_cover, sign_upload},
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/cloudinary-sign", post(sign_cover_upload_handler))
        .route("/cover-commit", post(commit_cover_handler))
}

async fn sign_cover_upload_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<SignCoverUploadInput>,
) -> AppResult<ApiResponse<UploadSignatureResponse>> {
    let data = sign_upload::sign_cover_upload(&state.cloudinary, auth_user.user_id, input)?;
    Ok(ApiResponse::ok(
        data,
        "Tanda tangan unggah sampul Cloudinary berhasil dibuat",
        correlation_id.as_str(),
    ))
}

async fn commit_cover_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<CommitCoverInput>,
) -> AppResult<ApiResponse<ActionStatusResponse>> {
    let data = commit_cover::execute(&state.media_repo, auth_user.user_id, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Metadata sampul buku berhasil disimpan",
        correlation_id.as_str(),
    ))
}
