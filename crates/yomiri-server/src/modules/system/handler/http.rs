//! Axum HTTP routes for `/health` and `/ready`.

use axum::{Router, extract::State, routing::get};

use crate::{
    AppState,
    domain::system::{HealthStatus, ReadinessStatus},
    modules::system::usecase::{
        get_health,
        get_readiness::{self, ReadinessSnapshot},
    },
    pkg::{
        middleware::correlation_id::CorrelationId, response::ApiResponse,
        storage::ObjectStoragePort,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health_handler))
        .route("/ready", get(readiness_handler))
}

async fn health_handler(correlation_id: CorrelationId) -> ApiResponse<HealthStatus> {
    let data = get_health::execute();
    ApiResponse::ok(data, "Layanan Yomiri aktif", correlation_id.as_str())
}

async fn readiness_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
) -> ApiResponse<ReadinessStatus> {
    let database_connected = state.db.ping().await;
    let snapshot = ReadinessSnapshot {
        database_configured: state.db.is_configured(),
        database_connected,
        cache_l2_configured: state.cache.is_l2_configured(),
        cloudinary_configured: state.cloudinary.is_configured(),
        b2_configured: state.b2.is_configured(),
        smtp_configured: state.mailer.is_smtp_configured(),
    };
    let data = get_readiness::execute(snapshot);
    ApiResponse::ok(
        data,
        "Status kesiapan infrastruktur Yomiri",
        correlation_id.as_str(),
    )
}
