//! Axum HTTP routes for `/api/v1/sync/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::sync::{SyncPullRequest, SyncPullResponse, SyncPushRequest, SyncPushResponse},
    modules::sync::usecase::delta_sync,
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/push", post(push_handler))
        .route("/pull", post(pull_handler))
}

async fn push_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<SyncPushRequest>,
) -> AppResult<ApiResponse<SyncPushResponse>> {
    let data = delta_sync::push(&state.sync_repo, auth_user.user_id, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Delta sinkronisasi berhasil dikirim",
        correlation_id.as_str(),
    ))
}

async fn pull_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<SyncPullRequest>,
) -> AppResult<ApiResponse<SyncPullResponse>> {
    let data = delta_sync::pull(&state.sync_repo, auth_user.user_id, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Delta sinkronisasi berhasil ditarik",
        correlation_id.as_str(),
    ))
}
