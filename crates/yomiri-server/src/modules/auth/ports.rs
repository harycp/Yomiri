//! Persistence port for manual authentication entities (`users`, `auth_sessions`, `user_devices`).

use std::future::Future;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{
    domain::auth::{User, UserDeviceDto},
    pkg::error::AppResult,
};

#[derive(Debug, Clone)]
pub struct StoredRefreshSession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub expires_at: DateTime<Utc>,
}

pub trait AuthStore: Send + Sync + Clone + 'static {
    fn find_user_by_email(
        &self,
        email: &str,
    ) -> impl Future<Output = AppResult<Option<(User, String)>>> + Send;

    fn find_user_by_id(
        &self,
        user_id: Uuid,
    ) -> impl Future<Output = AppResult<Option<User>>> + Send;

    fn create_user(
        &self,
        user_id: Uuid,
        email: &str,
        password_hash: &str,
        display_name: &str,
    ) -> impl Future<Output = AppResult<User>> + Send;

    fn mark_email_verified(
        &self,
        email: &str,
    ) -> impl Future<Output = AppResult<Option<User>>> + Send;

    fn update_password_by_email(
        &self,
        email: &str,
        password_hash: &str,
    ) -> impl Future<Output = AppResult<bool>> + Send;

    #[allow(clippy::too_many_arguments)]
    fn upsert_device_session(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        device_id: &str,
        device_name: &str,
        platform: &str,
        app_version: &str,
        refresh_token_hash: &str,
        expires_at: DateTime<Utc>,
    ) -> impl Future<Output = AppResult<()>> + Send;

    fn find_valid_session_by_hash(
        &self,
        refresh_token_hash: &str,
    ) -> impl Future<Output = AppResult<Option<StoredRefreshSession>>> + Send;

    #[allow(clippy::too_many_arguments)]
    fn rotate_refresh_session(
        &self,
        old_session_id: Uuid,
        new_session_id: Uuid,
        user_id: Uuid,
        device_id: &str,
        device_name: &str,
        platform: &str,
        new_refresh_token_hash: &str,
        new_expires_at: DateTime<Utc>,
    ) -> impl Future<Output = AppResult<()>> + Send;

    fn revoke_sessions(
        &self,
        user_id: Option<Uuid>,
        refresh_token_hash: Option<&str>,
        device_id: Option<&str>,
    ) -> impl Future<Output = AppResult<()>> + Send;

    fn list_user_devices(
        &self,
        user_id: Uuid,
    ) -> impl Future<Output = AppResult<Vec<UserDeviceDto>>> + Send;

    fn revoke_device(
        &self,
        user_id: Uuid,
        device_id: &str,
    ) -> impl Future<Output = AppResult<bool>> + Send;
}
