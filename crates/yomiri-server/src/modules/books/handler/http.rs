//! Axum HTTP routes for `/api/v1/books/*`.

use axum::{Json, Router, extract::State, routing::post};

use crate::{
    AppState,
    domain::books::{MetadataLookupInput, MetadataLookupResponseDto},
    modules::books::usecase::metadata_lookup,
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/metadata-lookup", post(metadata_lookup_handler))
}

async fn metadata_lookup_handler(
    State(state): State<AppState>,
    _auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Json(input): Json<MetadataLookupInput>,
) -> AppResult<ApiResponse<MetadataLookupResponseDto>> {
    let data = metadata_lookup::execute(&state.cache, &state.catalog_repo, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Hasil pencarian metadata buku",
        correlation_id.as_str(),
    ))
}
