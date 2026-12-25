//! PostgreSQL adapter for manual authentication (`users`, `auth_sessions`, `user_devices`).

use chrono::{DateTime, Utc};
use sqlx_core::{error::Error as SqlxError, query::query, row::Row};
use sqlx_postgres::{PgPool, PgRow};
use uuid::Uuid;

use crate::{
    domain::auth::{User, UserDeviceDto},
    modules::auth::ports::{AuthStore, StoredRefreshSession},
    pkg::{
        database::PgDatabase,
        error::{AppError, AppResult, ErrorReason},
    },
};

#[derive(Clone, Default)]
pub struct PostgresAuthRepository {
    db: PgDatabase,
}

impl PostgresAuthRepository {
    #[must_use]
    pub fn new(db: PgDatabase) -> Self {
        Self { db }
    }

    fn pool(&self) -> AppResult<&PgPool> {
        self.db.pool()
    }
}

fn map_user_row(row: &PgRow) -> User {
    User {
        id: row.get("id"),
        email: row.get("email"),
        display_name: row.get("display_name"),
        avatar_url: row.get("avatar_url"),
        email_verified_at: row.get("email_verified_at"),
        created_at: row.get("created_at"),
    }
}

fn map_db_err(context: &str, err: SqlxError) -> AppError {
    if let SqlxError::Database(ref db_err) = err
        && db_err.code().as_deref() == Some("23505")
    {
        return AppError::conflict(
            ErrorReason::EmailAlreadyRegistered,
            "Email ini sudah terdaftar",
        )
        .with_source(format!("{context}: {err}"));
    }
    AppError::internal(format!("{context}: {err}"))
}

impl AuthStore for PostgresAuthRepository {
    async fn find_user_by_email(&self, email: &str) -> AppResult<Option<(User, String)>> {
        let pool = self.pool()?;
        let row = query(
            "SELECT id, email, display_name, avatar_url, email_verified_at, created_at, password_hash \
             FROM public.users \
             WHERE lower(email) = lower($1) AND is_active = true \
             LIMIT 1",
        )
        .bind(email)
        .fetch_optional(pool)
        .await
        .map_err(|e| map_db_err("find_user_by_email", e))?;

        Ok(row.map(|r| {
            let password_hash: String = r.get("password_hash");
            (map_user_row(&r), password_hash)
        }))
    }

    async fn find_user_by_id(&self, user_id: Uuid) -> AppResult<Option<User>> {
        let pool = self.pool()?;
        let row = query(
            "SELECT id, email, display_name, avatar_url, email_verified_at, created_at \
             FROM public.users \
             WHERE id = $1 AND is_active = true \
             LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| map_db_err("find_user_by_id", e))?;

        Ok(row.map(|r| map_user_row(&r)))
    }

    async fn create_user(
        &self,
        user_id: Uuid,
        email: &str,
        password_hash: &str,
        display_name: &str,
    ) -> AppResult<User> {
        let pool = self.pool()?;
        let row = query(
            "INSERT INTO public.users (id, email, display_name, password_hash) \
             VALUES ($1, $2, $3, $4) \
             RETURNING id, email, display_name, avatar_url, email_verified_at, created_at",
        )
        .bind(user_id)
        .bind(email)
        .bind(display_name)
        .bind(password_hash)
        .fetch_one(pool)
        .await
        .map_err(|e| map_db_err("create_user", e))?;

        Ok(map_user_row(&row))
    }

    async fn mark_email_verified(&self, email: &str) -> AppResult<Option<User>> {
        let pool = self.pool()?;
        let row = query(
            "UPDATE public.users \
             SET email_verified_at = COALESCE(email_verified_at, now()), updated_at = now() \
             WHERE lower(email) = lower($1) AND is_active = true \
             RETURNING id, email, display_name, avatar_url, email_verified_at, created_at",
        )
        .bind(email)
        .fetch_optional(pool)
        .await
        .map_err(|e| map_db_err("mark_email_verified", e))?;

        Ok(row.map(|r| map_user_row(&r)))
    }

    async fn update_password_by_email(&self, email: &str, password_hash: &str) -> AppResult<bool> {
        let pool = self.pool()?;
        let res = query(
            "UPDATE public.users \
             SET password_hash = $2, updated_at = now() \
             WHERE lower(email) = lower($1) AND is_active = true",
        )
        .bind(email)
        .bind(password_hash)
        .execute(pool)
        .await
        .map_err(|e| map_db_err("update_password_by_email", e))?;

        Ok(res.rows_affected() > 0)
    }

    async fn upsert_device_session(
        &self,
        session_id: Uuid,
        user_id: Uuid,
        device_id: &str,
        device_name: &str,
        platform: &str,
        app_version: &str,
        refresh_token_hash: &str,
        expires_at: DateTime<Utc>,
    ) -> AppResult<()> {
        let pool = self.pool()?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| map_db_err("begin upsert_device_session", e))?;

        query(
            "INSERT INTO public.user_devices (id, user_id, device_name, platform, app_version, last_seen_at) \
             VALUES ($1, $2, $3, $4, $5, now()) \
             ON CONFLICT (user_id, id) DO UPDATE SET \
               device_name = EXCLUDED.device_name, \
               platform = EXCLUDED.platform, \
               app_version = EXCLUDED.app_version, \
               last_seen_at = now()",
        )
        .bind(device_id)
        .bind(user_id)
        .bind(device_name)
        .bind(platform)
        .bind(app_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("upsert user_devices", e))?;

        query(
            "INSERT INTO public.auth_sessions \
             (id, user_id, device_id, device_name, platform, refresh_token_hash, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(device_id)
        .bind(device_name)
        .bind(platform)
        .bind(refresh_token_hash)
        .bind(expires_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("insert auth_sessions", e))?;

        tx.commit()
            .await
            .map_err(|e| map_db_err("commit upsert_device_session", e))?;

        Ok(())
    }

    async fn find_valid_session_by_hash(
        &self,
        refresh_token_hash: &str,
    ) -> AppResult<Option<StoredRefreshSession>> {
        let pool = self.pool()?;
        let row = query(
            "SELECT id, user_id, device_id, device_name, platform, expires_at \
             FROM public.auth_sessions \
             WHERE refresh_token_hash = $1 \
               AND revoked_at IS NULL \
               AND expires_at > now() \
             LIMIT 1",
        )
        .bind(refresh_token_hash)
        .fetch_optional(pool)
        .await
        .map_err(|e| map_db_err("find_valid_session_by_hash", e))?;

        Ok(row.map(|r| StoredRefreshSession {
            id: r.get("id"),
            user_id: r.get("user_id"),
            device_id: r.get("device_id"),
            device_name: r.get("device_name"),
            platform: r.get("platform"),
            expires_at: r.get("expires_at"),
        }))
    }

    async fn rotate_refresh_session(
        &self,
        old_session_id: Uuid,
        new_session_id: Uuid,
        user_id: Uuid,
        device_id: &str,
        device_name: &str,
        platform: &str,
        new_refresh_token_hash: &str,
        new_expires_at: DateTime<Utc>,
    ) -> AppResult<()> {
        let pool = self.pool()?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| map_db_err("begin rotate_refresh_session", e))?;

        query(
            "UPDATE public.auth_sessions \
             SET revoked_at = now(), last_used_at = now() \
             WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(old_session_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("revoke old auth_session", e))?;

        query(
            "INSERT INTO public.auth_sessions \
             (id, user_id, device_id, device_name, platform, refresh_token_hash, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(new_session_id)
        .bind(user_id)
        .bind(device_id)
        .bind(device_name)
        .bind(platform)
        .bind(new_refresh_token_hash)
        .bind(new_expires_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("insert rotated auth_session", e))?;

        query(
            "UPDATE public.user_devices \
             SET last_seen_at = now() \
             WHERE user_id = $1 AND id = $2",
        )
        .bind(user_id)
        .bind(device_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("touch user_device", e))?;

        tx.commit()
            .await
            .map_err(|e| map_db_err("commit rotate_refresh_session", e))?;

        Ok(())
    }

    async fn revoke_sessions(
        &self,
        user_id: Option<Uuid>,
        refresh_token_hash: Option<&str>,
        device_id: Option<&str>,
    ) -> AppResult<()> {
        let pool = self.pool()?;
        if let Some(hash) = refresh_token_hash {
            query(
                "UPDATE public.auth_sessions \
                 SET revoked_at = now() \
                 WHERE refresh_token_hash = $1 AND revoked_at IS NULL",
            )
            .bind(hash)
            .execute(pool)
            .await
            .map_err(|e| map_db_err("revoke session by hash", e))?;
        }

        if let (Some(uid), Some(did)) = (user_id, device_id) {
            query(
                "UPDATE public.auth_sessions \
                 SET revoked_at = now() \
                 WHERE user_id = $1 AND device_id = $2 AND revoked_at IS NULL",
            )
            .bind(uid)
            .bind(did)
            .execute(pool)
            .await
            .map_err(|e| map_db_err("revoke session by device", e))?;
        }
        Ok(())
    }

    async fn list_user_devices(&self, user_id: Uuid) -> AppResult<Vec<UserDeviceDto>> {
        let pool = self.pool()?;
        let rows = query(
            "SELECT id, user_id, device_name, platform, app_version, last_seen_at \
             FROM public.user_devices \
             WHERE user_id = $1 \
             ORDER BY last_seen_at DESC",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|e| map_db_err("list_user_devices", e))?;

        Ok(rows
            .into_iter()
            .map(|r| UserDeviceDto {
                id: r.get("id"),
                user_id: r.get("user_id"),
                device_name: r.get("device_name"),
                platform: r.get("platform"),
                app_version: r.get("app_version"),
                last_seen_at: r.get("last_seen_at"),
                is_current: false,
            })
            .collect())
    }

    async fn revoke_device(&self, user_id: Uuid, device_id: &str) -> AppResult<bool> {
        let pool = self.pool()?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| map_db_err("begin revoke_device", e))?;

        query(
            "UPDATE public.auth_sessions \
             SET revoked_at = now() \
             WHERE user_id = $1 AND device_id = $2 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .bind(device_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("revoke device sessions", e))?;

        let deleted = query(
            "DELETE FROM public.user_devices \
             WHERE user_id = $1 AND id = $2",
        )
        .bind(user_id)
        .bind(device_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db_err("delete user_device", e))?;

        tx.commit()
            .await
            .map_err(|e| map_db_err("commit revoke_device", e))?;

        Ok(deleted.rows_affected() > 0)
    }
}
