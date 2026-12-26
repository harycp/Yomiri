//! Axum HTTP routes for `/api/v1/storage/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::storage::{B2PresignDownloadInput, B2PresignUploadInput, PresignedUrlOutput},
    modules::storage::usecase::presign,
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b2-presign-upload", post(b2_presign_upload_handler))
        .route("/b2-presign-download", post(b2_presign_download_handler))
        // Older app builds use these paths. Both issue B2 URLs.
        .route("/r2-presign-upload", post(b2_presign_upload_handler))
        .route("/r2-presign-download", post(b2_presign_download_handler))
}

async fn b2_presign_upload_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<B2PresignUploadInput>,
) -> AppResult<ApiResponse<PresignedUrlOutput>> {
    let data = presign::presign_upload(&state.b2, auth_user.user_id, input)?;
    Ok(ApiResponse::ok(
        data,
        "Tautan unggah sementara Backblaze B2 berhasil dibuat",
        correlation_id.as_str(),
    ))
}

async fn b2_presign_download_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<B2PresignDownloadInput>,
) -> AppResult<ApiResponse<PresignedUrlOutput>> {
    let data = presign::presign_download(&state.b2, auth_user.user_id, input)?;
    Ok(ApiResponse::ok(
        data,
        "Tautan unduh sementara Backblaze B2 berhasil dibuat",
        correlation_id.as_str(),
    ))
}
