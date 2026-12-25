//! Axum HTTP routes for `/api/v1/mail/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::mail::{SendToKindleInput, SendToKindleReceipt},
    modules::mail::usecase::send_to_kindle,
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/send-to-kindle", post(send_to_kindle_handler))
}

async fn send_to_kindle_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<SendToKindleInput>,
) -> AppResult<ApiResponse<SendToKindleReceipt>> {
    let data =
        send_to_kindle::execute(&state.cache, &state.mailer, auth_user.user_id, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Berkas buku berhasil dikirim ke perangkat Kindle",
        correlation_id.as_str(),
    ))
}
