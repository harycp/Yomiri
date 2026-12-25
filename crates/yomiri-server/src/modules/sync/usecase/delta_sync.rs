//! Pure delta-sync push & pull orchestration usecases.

use chrono::Utc;
use uuid::Uuid;

use crate::{
    domain::sync::{SyncPullRequest, SyncPullResponse, SyncPushRequest, SyncPushResponse},
    modules::sync::ports::SyncStore,
    pkg::error::{AppError, AppResult, FieldViolation},
};

pub async fn push<S: SyncStore>(
    store: &S,
    user_id: Uuid,
    input: SyncPushRequest,
) -> AppResult<SyncPushResponse> {
    if input.device_id.trim().is_empty() {
        return Err(AppError::validation(vec![FieldViolation::new(
            "deviceId",
            "Identifier perangkat wajib disertakan",
        )]));
    }

    if input.bundle.record_count() == 0 {
        return Ok(SyncPushResponse {
            server_time: Utc::now(),
            accepted_records: 0,
            skipped_conflicts: 0,
        });
    }

    store.push_delta(user_id, input.bundle).await
}

pub async fn pull<S: SyncStore>(
    store: &S,
    user_id: Uuid,
    input: SyncPullRequest,
) -> AppResult<SyncPullResponse> {
    let device_id = input.device_id.trim();
    if device_id.is_empty() {
        return Err(AppError::validation(vec![FieldViolation::new(
            "deviceId",
            "Identifier perangkat wajib disertakan",
        )]));
    }

    let bundle = store.pull_delta(user_id, device_id, input.since).await?;
    Ok(SyncPullResponse {
        server_time: Utc::now(),
        bundle,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use yomiri_models::SyncDeltaBundle;

    use super::*;

    #[derive(Clone, Default)]
    struct MockSyncStore {
        stored: Arc<Mutex<Option<SyncDeltaBundle>>>,
    }

    impl SyncStore for MockSyncStore {
        async fn push_delta(
            &self,
            _user_id: Uuid,
            bundle: SyncDeltaBundle,
        ) -> AppResult<SyncPushResponse> {
            let count = bundle.record_count();
            *self.stored.lock().expect("lock") = Some(bundle);
            Ok(SyncPushResponse {
                server_time: Utc::now(),
                accepted_records: count,
                skipped_conflicts: 0,
            })
        }

        async fn pull_delta(
            &self,
            _user_id: Uuid,
            device_id: &str,
            _since: Option<chrono::DateTime<Utc>>,
        ) -> AppResult<SyncDeltaBundle> {
            let mut out = self
                .stored
                .lock()
                .expect("lock")
                .clone()
                .unwrap_or_default();
            out.device_id = device_id.to_string();
            Ok(out)
        }
    }

    #[tokio::test]
    async fn push_empty_short_circuits_and_pull_returns_stored_delta() {
        let store = MockSyncStore::default();
        let uid = Uuid::now_v7();

        let empty_res = push(
            &store,
            uid,
            SyncPushRequest {
                device_id: "dev-1".to_string(),
                bundle: SyncDeltaBundle::default(),
            },
        )
        .await
        .expect("empty push");
        assert_eq!(empty_res.accepted_records, 0);

        let pulled = pull(
            &store,
            uid,
            SyncPullRequest {
                since: None,
                device_id: "dev-2".to_string(),
            },
        )
        .await
        .expect("pull");
        assert_eq!(pulled.bundle.device_id, "dev-2");
    }
}
