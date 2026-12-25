//! Axum HTTP routes for `/api/v1/storage/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::storage::{PresignedUrlOutput, R2PresignDownloadInput, R2PresignUploadInput},
    modules::storage::usecase::presign,
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/r2-presign-upload", post(r2_presign_upload_handler))
        .route("/r2-presign-download", post(r2_presign_download_handler))
}

async fn r2_presign_upload_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<R2PresignUploadInput>,
) -> AppResult<ApiResponse<PresignedUrlOutput>> {
    let data = presign::presign_upload(&state.r2, auth_user.user_id, input)?;
    Ok(ApiResponse::ok(
        data,
        "Tautan unggah pre-signed R2 berhasil dibuat",
        correlation_id.as_str(),
    ))
}

async fn r2_presign_download_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<R2PresignDownloadInput>,
) -> AppResult<ApiResponse<PresignedUrlOutput>> {
    let data = presign::presign_download(&state.r2, auth_user.user_id, input)?;
    Ok(ApiResponse::ok(
        data,
        "Tautan unduh pre-signed R2 berhasil dibuat",
        correlation_id.as_str(),
    ))
}
