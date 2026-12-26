//! `yomiri-server` — Clean Architecture Gateway API for yomiri (Desktop & Android).
//!
//! # Layer Boundaries (enforced by `tests/architecture_boundaries.rs`)
//! - `domain/` — Pure entities & DTOs (zero HTTP, DB, cache, or external driver imports).
//! - `modules/<feature>/usecase/` — Pure business orchestration depending only on ports.
//! - `modules/<feature>/handler/` — Thin Axum HTTP adapters calling `usecase/` (never `repository/`).
//! - `modules/<feature>/repository/` — Database adapters implementing `ports.rs` (zero HTTP imports).
//! - `pkg/` — Shared infrastructure primitives (`cache`, `database`, `error`, `mailer`, `middleware`, `response`, `security`, `storage`).

pub mod config;
pub mod domain;
pub mod modules;
pub mod pkg;

use axum::{Router, extract::DefaultBodyLimit, middleware};
use tower_http::{catch_panic::CatchPanicLayer, cors::CorsLayer, trace::TraceLayer};

use crate::{
    config::AppConfig,
    modules::{
        auth::repository::postgres::PostgresAuthRepository,
        books::repository::catalog::ExternalCatalogRepository,
        media::repository::postgres::PostgresMediaRepository,
        sync::repository::postgres::PostgresSyncRepository,
    },
    pkg::{
        cache::HybridCache,
        database::PgDatabase,
        error::AppResult,
        mailer::AppMailer,
        middleware::correlation_id::correlation_id_middleware,
        storage::{B2Presigner, CloudinaryClient},
    },
};

const MAX_HTTP_BODY_BYTES: usize = 28 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: PgDatabase,
    pub cache: HybridCache,
    pub mailer: AppMailer,
    pub cloudinary: CloudinaryClient,
    pub b2: B2Presigner,
    pub auth_repo: PostgresAuthRepository,
    pub media_repo: PostgresMediaRepository,
    pub sync_repo: PostgresSyncRepository,
    pub catalog_repo: ExternalCatalogRepository,
}

impl AppState {
    pub fn from_config(config: AppConfig) -> AppResult<Self> {
        config.validate()?;
        let db = PgDatabase::from_optional_url(config.database_url.as_ref())?;
        let cache = HybridCache::from_config(&config.redis)?;
        let mailer = AppMailer::from_config(&config.smtp);
        let cloudinary = CloudinaryClient::from_config(&config.cloudinary)?;
        let b2 = B2Presigner::from_config(config.b2.clone());
        let auth_repo = PostgresAuthRepository::new(db.clone());
        let media_repo = PostgresMediaRepository::new(db.clone());
        let sync_repo = PostgresSyncRepository::new(db.clone());
        let catalog_repo = ExternalCatalogRepository::new();

        Ok(Self {
            config,
            db,
            cache,
            mailer,
            cloudinary,
            b2,
            auth_repo,
            media_repo,
            sync_repo,
            catalog_repo,
        })
    }
}

pub fn build_router(state: AppState) -> Router {
    let api_v1 = Router::new()
        .nest("/auth", modules::auth::handler::routes())
        .nest("/books", modules::books::handler::routes())
        .nest("/media", modules::media::handler::routes())
        .nest("/mail", modules::mail::handler::routes())
        .nest("/storage", modules::storage::handler::routes())
        .nest("/sync", modules::sync::handler::routes());

    Router::new()
        .merge(modules::system::handler::routes())
        .nest("/api/v1", api_v1)
        .layer(DefaultBodyLimit::max(MAX_HTTP_BODY_BYTES))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .layer(CatchPanicLayer::new())
        .layer(middleware::from_fn(correlation_id_middleware))
        .with_state(state)
}
