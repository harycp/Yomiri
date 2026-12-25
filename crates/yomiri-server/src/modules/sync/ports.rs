//! Persistence port for PostgreSQL transactional row-level delta synchronization.

use std::future::Future;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{
    domain::sync::{SyncDeltaBundle, SyncPushResponse},
    pkg::error::AppResult,
};

pub trait SyncStore: Send + Sync + Clone + 'static {
    fn push_delta(
        &self,
        user_id: Uuid,
        bundle: SyncDeltaBundle,
    ) -> impl Future<Output = AppResult<SyncPushResponse>> + Send;

    fn pull_delta(
        &self,
        user_id: Uuid,
        device_id: &str,
        since: Option<DateTime<Utc>>,
    ) -> impl Future<Output = AppResult<SyncDeltaBundle>> + Send;
}
