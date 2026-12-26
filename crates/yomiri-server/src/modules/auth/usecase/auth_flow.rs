//! Pure manual authentication, token rotation, & device session usecases.

use chrono::{Duration, Utc};
use uuid::Uuid;

use crate::{
    config::JwtConfig,
    domain::auth::{
        ActionStatusResponse, AuthTokenPair, ClientPlatform, LoginInput, LogoutInput, OtpPurpose,
        RefreshInput, RegisterInput, ResetPasswordInput, User, UserDeviceDto, VerifyOtpInput,
        VerifyOtpResponse,
    },
    modules::auth::ports::AuthStore,
    pkg::{
        cache::OtpCachePort,
        constants::{OTP_TTL_SECS, OTP_VERIFY_LIMIT},
        error::{AppError, AppResult, ErrorReason, FieldViolation},
        security::{
            jwt::{generate_opaque_refresh_token, issue_access_token_with_device},
            otp::sha256_hex,
            password::{hash_password, validate_password, verify_password},
        },
    },
};

const DEFAULT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub async fn register<A: AuthStore>(
    auth_store: &A,
    jwt_cfg: &JwtConfig,
    input: RegisterInput,
) -> AppResult<AuthTokenPair> {
    let email = normalize_email(&input.email)?;
    let device_id = validate_device_id(&input.device_id)?;
    let device_name = sanitize_device_name(&input.device_name);
    let display_name = input
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| default_display_name(&email));

    if auth_store.find_user_by_email(&email).await?.is_some() {
        return Err(AppError::conflict(
            ErrorReason::EmailAlreadyRegistered,
            "Email ini sudah terdaftar",
        ));
    }

    let password_hash = hash_password(&input.password)?;
    let user_id = Uuid::now_v7();
    let user = auth_store
        .create_user(user_id, &email, &password_hash, &display_name)
        .await?;

    issue_session_tokens(
        auth_store,
        jwt_cfg,
        user,
        &device_id,
        &device_name,
        input.platform,
    )
    .await
}

pub async fn login<A: AuthStore>(
    auth_store: &A,
    jwt_cfg: &JwtConfig,
    input: LoginInput,
) -> AppResult<AuthTokenPair> {
    let email = normalize_email(&input.email)?;
    let device_id = validate_device_id(&input.device_id)?;
    let device_name = sanitize_device_name(&input.device_name);

    let Some((user, password_hash)) = auth_store.find_user_by_email(&email).await? else {
        return Err(AppError::unauthorized(
            ErrorReason::InvalidCredentials,
            "Email atau kata sandi salah",
        ));
    };

    if !verify_password(&input.password, &password_hash)? {
        return Err(AppError::unauthorized(
            ErrorReason::InvalidCredentials,
            "Email atau kata sandi salah",
        ));
    }

    issue_session_tokens(
        auth_store,
        jwt_cfg,
        user,
        &device_id,
        &device_name,
        input.platform,
    )
    .await
}

async fn claim_otp<C: OtpCachePort>(
    cache: &C,
    email: &str,
    purpose: OtpPurpose,
    code: &str,
) -> AppResult<()> {
    let code = code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::validation(vec![FieldViolation::new(
            "code",
            "Kode OTP harus 6 digit angka",
        )]));
    }

    let key = format!("otp:{}:{email}", purpose.as_str());
    let (allowed, _) = cache
        .check_rate_limit(
            &format!("rl:verify:{key}"),
            OTP_VERIFY_LIMIT,
            OTP_TTL_SECS as i64,
        )
        .await?;
    if !allowed {
        return Err(AppError::rate_limited(
            "Batas verifikasi OTP tercapai. Silakan coba lagi nanti.",
        ));
    }
    let invalid = || {
        AppError::bad_request(
            ErrorReason::InvalidOrExpiredOtp,
            "Kode OTP tidak valid atau sudah kedaluwarsa",
        )
    };
    let expected = cache.get_str(&key).await?.ok_or_else(invalid)?;
    if !constant_time_str_eq(&sha256_hex(code), &expected)
        || !cache.consume_otp(&key, &expected).await?
    {
        return Err(invalid());
    }
    Ok(())
}

pub async fn verify_otp<C: OtpCachePort, A: AuthStore>(
    cache: &C,
    auth_store: &A,
    jwt_cfg: &JwtConfig,
    input: VerifyOtpInput,
) -> AppResult<VerifyOtpResponse> {
    let email = normalize_email(&input.email)?;
    claim_otp(cache, &email, input.purpose, &input.code).await?;

    let tokens = match input.purpose {
        OtpPurpose::VerifyEmail => {
            let user = auth_store.mark_email_verified(&email).await?;
            match (user, input.device_id) {
                (Some(u), Some(did)) if !did.trim().is_empty() => {
                    let clean_did = validate_device_id(&did)?;
                    let dname = sanitize_device_name(
                        input.device_name.as_deref().unwrap_or("Yomiri Desktop"),
                    );
                    let platform = input.platform.unwrap_or(ClientPlatform::Desktop);
                    Some(
                        issue_session_tokens(auth_store, jwt_cfg, u, &clean_did, &dname, platform)
                            .await?,
                    )
                }
                _ => None,
            }
        }
        OtpPurpose::LoginOtp => {
            let Some((user, _hash)) = auth_store.find_user_by_email(&email).await? else {
                return Err(AppError::not_found(
                    ErrorReason::NotFound,
                    "Akun dengan email ini tidak ditemukan",
                ));
            };
            let verified_user = auth_store
                .mark_email_verified(&email)
                .await?
                .unwrap_or(user);
            let did = validate_device_id(input.device_id.as_deref().unwrap_or(""))?;
            let dname =
                sanitize_device_name(input.device_name.as_deref().unwrap_or("Yomiri Desktop"));
            let platform = input.platform.unwrap_or(ClientPlatform::Desktop);
            Some(
                issue_session_tokens(auth_store, jwt_cfg, verified_user, &did, &dname, platform)
                    .await?,
            )
        }
        OtpPurpose::ResetPassword => None,
    };

    Ok(VerifyOtpResponse {
        verified: true,
        purpose: input.purpose,
        tokens,
    })
}

pub async fn reset_password<C: OtpCachePort, A: AuthStore>(
    cache: &C,
    auth_store: &A,
    input: ResetPasswordInput,
) -> AppResult<ActionStatusResponse> {
    let email = normalize_email(&input.email)?;
    validate_password(&input.new_password)?;
    claim_otp(cache, &email, OtpPurpose::ResetPassword, &input.code).await?;
    let new_hash = hash_password(&input.new_password)?;
    let updated = auth_store
        .update_password_by_email(&email, &new_hash)
        .await?;
    if !updated {
        return Err(AppError::not_found(
            ErrorReason::NotFound,
            "Akun tidak ditemukan",
        ));
    }

    Ok(ActionStatusResponse { ok: true })
}

pub async fn refresh_tokens<A: AuthStore>(
    auth_store: &A,
    jwt_cfg: &JwtConfig,
    input: RefreshInput,
) -> AppResult<AuthTokenPair> {
    let refresh_token = input.refresh_token.trim();
    if refresh_token.is_empty() {
        return Err(AppError::unauthorized(
            ErrorReason::Unauthorized,
            "Token penyegar wajib disertakan",
        ));
    }
    let device_id = validate_device_id(&input.device_id)?;
    let old_hash = sha256_hex(refresh_token);

    let Some(session) = auth_store.find_valid_session_by_hash(&old_hash).await? else {
        return Err(AppError::unauthorized(
            ErrorReason::Unauthorized,
            "Sesi refresh token tidak valid atau sudah dicabut",
        ));
    };

    if session.device_id != device_id || session.expires_at <= Utc::now() {
        return Err(AppError::unauthorized(
            ErrorReason::Unauthorized,
            "Perangkat sesi tidak cocok atau telah kedaluwarsa",
        ));
    }

    let Some(user) = auth_store.find_user_by_id(session.user_id).await? else {
        return Err(AppError::unauthorized(
            ErrorReason::Unauthorized,
            "Pengguna sesi tidak lagi aktif",
        ));
    };

    let new_refresh = generate_opaque_refresh_token();
    let new_hash = sha256_hex(&new_refresh);
    let new_expires_at = Utc::now() + Duration::seconds(jwt_cfg.refresh_ttl_secs);
    let new_session_id = Uuid::now_v7();

    auth_store
        .rotate_refresh_session(
            session.id,
            new_session_id,
            user.id,
            &session.device_id,
            &session.device_name,
            &session.platform,
            &new_hash,
            new_expires_at,
        )
        .await?;

    let access_token = issue_access_token_with_device(
        user.id,
        &user.email,
        Some(&session.device_id),
        &jwt_cfg.access_secret,
        jwt_cfg.access_ttl_secs,
    )?;

    Ok(AuthTokenPair {
        access_token,
        refresh_token: new_refresh,
        expires_in_seconds: jwt_cfg.access_ttl_secs,
        user,
    })
}

pub async fn logout<A: AuthStore>(
    auth_store: &A,
    user_id: Option<Uuid>,
    input: LogoutInput,
) -> AppResult<ActionStatusResponse> {
    let token_hash = input
        .refresh_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sha256_hex);

    let device_id = input
        .device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    auth_store
        .revoke_sessions(user_id, token_hash.as_deref(), device_id)
        .await?;
    Ok(ActionStatusResponse { ok: true })
}

pub async fn get_me<A: AuthStore>(auth_store: &A, user_id: Uuid) -> AppResult<User> {
    auth_store
        .find_user_by_id(user_id)
        .await?
        .ok_or_else(|| AppError::not_found(ErrorReason::NotFound, "Akun pengguna tidak ditemukan"))
}

pub async fn list_devices<A: AuthStore>(
    auth_store: &A,
    user_id: Uuid,
    current_device_id: Option<&str>,
) -> AppResult<Vec<UserDeviceDto>> {
    let mut devices = auth_store.list_user_devices(user_id).await?;
    if let Some(current) = current_device_id {
        for dev in &mut devices {
            if dev.id == current {
                dev.is_current = true;
            }
        }
    }
    Ok(devices)
}

pub async fn revoke_device<A: AuthStore>(
    auth_store: &A,
    user_id: Uuid,
    device_id: &str,
) -> AppResult<ActionStatusResponse> {
    let clean_did = validate_device_id(device_id)?;
    let removed = auth_store.revoke_device(user_id, &clean_did).await?;
    if !removed {
        return Err(AppError::not_found(
            ErrorReason::NotFound,
            "Perangkat tidak ditemukan",
        ));
    }
    Ok(ActionStatusResponse { ok: true })
}

async fn issue_session_tokens<A: AuthStore>(
    auth_store: &A,
    jwt_cfg: &JwtConfig,
    user: User,
    device_id: &str,
    device_name: &str,
    platform: ClientPlatform,
) -> AppResult<AuthTokenPair> {
    let access_token = issue_access_token_with_device(
        user.id,
        &user.email,
        Some(device_id),
        &jwt_cfg.access_secret,
        jwt_cfg.access_ttl_secs,
    )?;
    let refresh_token = generate_opaque_refresh_token();
    let refresh_hash = sha256_hex(&refresh_token);
    let expires_at = Utc::now() + Duration::seconds(jwt_cfg.refresh_ttl_secs);

    auth_store
        .upsert_device_session(
            Uuid::now_v7(),
            user.id,
            device_id,
            device_name,
            platform.as_str(),
            DEFAULT_APP_VERSION,
            &refresh_hash,
            expires_at,
        )
        .await?;

    Ok(AuthTokenPair {
        access_token,
        refresh_token,
        expires_in_seconds: jwt_cfg.access_ttl_secs,
        user,
    })
}

fn normalize_email(raw: &str) -> AppResult<String> {
    let email = raw.trim().to_ascii_lowercase();
    let mut parts = email.split('@');
    let valid = match (parts.next(), parts.next(), parts.next()) {
        (Some(local), Some(domain), None) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        _ => false,
    };
    if !valid {
        return Err(AppError::validation(vec![FieldViolation::new(
            "email",
            "Format alamat email tidak valid",
        )]));
    }
    Ok(email)
}

fn validate_device_id(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(AppError::validation(vec![FieldViolation::new(
            "deviceId",
            "Identifier perangkat wajib diisi",
        )]));
    }
    Ok(trimmed.to_string())
}

fn sanitize_device_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Yomiri Desktop".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn default_display_name(email: &str) -> String {
    email
        .split('@')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Pembaca Yomiri")
        .to_string()
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter()
        .zip(bb.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use chrono::DateTime;
    use secrecy::SecretString;

    use super::*;
    use crate::modules::auth::ports::StoredRefreshSession;
    use crate::{
        config::UpstashConfig,
        pkg::cache::{CachePort, HybridCache},
    };

    #[derive(Clone, Default)]
    struct MockAuthState {
        users: HashMap<Uuid, (User, String)>,
        sessions: HashMap<Uuid, (StoredRefreshSession, String, bool)>,
        devices: HashMap<(Uuid, String), UserDeviceDto>,
    }

    #[derive(Clone, Default)]
    struct MockAuthStore {
        inner: Arc<Mutex<MockAuthState>>,
    }

    impl AuthStore for MockAuthStore {
        async fn find_user_by_email(&self, email: &str) -> AppResult<Option<(User, String)>> {
            let guard = self.inner.lock().expect("lock");
            Ok(guard
                .users
                .values()
                .find(|(u, _)| u.email.eq_ignore_ascii_case(email))
                .cloned())
        }

        async fn find_user_by_id(&self, user_id: Uuid) -> AppResult<Option<User>> {
            let guard = self.inner.lock().expect("lock");
            Ok(guard.users.get(&user_id).map(|(u, _)| u.clone()))
        }

        async fn create_user(
            &self,
            user_id: Uuid,
            email: &str,
            password_hash: &str,
            display_name: &str,
        ) -> AppResult<User> {
            let mut guard = self.inner.lock().expect("lock");
            let user = User {
                id: user_id,
                email: email.to_string(),
                display_name: display_name.to_string(),
                avatar_url: None,
                email_verified_at: None,
                created_at: Utc::now(),
            };
            guard
                .users
                .insert(user_id, (user.clone(), password_hash.to_string()));
            Ok(user)
        }

        async fn mark_email_verified(&self, email: &str) -> AppResult<Option<User>> {
            let mut guard = self.inner.lock().expect("lock");
            for (u, _) in guard.users.values_mut() {
                if u.email.eq_ignore_ascii_case(email) {
                    u.email_verified_at = Some(Utc::now());
                    return Ok(Some(u.clone()));
                }
            }
            Ok(None)
        }

        async fn update_password_by_email(
            &self,
            email: &str,
            password_hash: &str,
        ) -> AppResult<bool> {
            let mut guard = self.inner.lock().expect("lock");
            for (u, hash) in guard.users.values_mut() {
                if u.email.eq_ignore_ascii_case(email) {
                    *hash = password_hash.to_string();
                    return Ok(true);
                }
            }
            Ok(false)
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
            let mut guard = self.inner.lock().expect("lock");
            guard.devices.insert(
                (user_id, device_id.to_string()),
                UserDeviceDto {
                    id: device_id.to_string(),
                    user_id,
                    device_name: device_name.to_string(),
                    platform: platform.to_string(),
                    app_version: app_version.to_string(),
                    last_seen_at: Utc::now(),
                    is_current: false,
                },
            );
            guard.sessions.insert(
                session_id,
                (
                    StoredRefreshSession {
                        id: session_id,
                        user_id,
                        device_id: device_id.to_string(),
                        device_name: device_name.to_string(),
                        platform: platform.to_string(),
                        expires_at,
                    },
                    refresh_token_hash.to_string(),
                    false,
                ),
            );
            Ok(())
        }

        async fn find_valid_session_by_hash(
            &self,
            refresh_token_hash: &str,
        ) -> AppResult<Option<StoredRefreshSession>> {
            let guard = self.inner.lock().expect("lock");
            Ok(guard
                .sessions
                .values()
                .find(|(_, hash, revoked)| !revoked && hash == refresh_token_hash)
                .map(|(sess, _, _)| sess.clone()))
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
            let mut guard = self.inner.lock().expect("lock");
            if let Some(entry) = guard.sessions.get_mut(&old_session_id) {
                entry.2 = true;
            }
            guard.sessions.insert(
                new_session_id,
                (
                    StoredRefreshSession {
                        id: new_session_id,
                        user_id,
                        device_id: device_id.to_string(),
                        device_name: device_name.to_string(),
                        platform: platform.to_string(),
                        expires_at: new_expires_at,
                    },
                    new_refresh_token_hash.to_string(),
                    false,
                ),
            );
            Ok(())
        }

        async fn revoke_sessions(
            &self,
            user_id: Option<Uuid>,
            refresh_token_hash: Option<&str>,
            device_id: Option<&str>,
        ) -> AppResult<()> {
            let mut guard = self.inner.lock().expect("lock");
            for (sess, hash, revoked) in guard.sessions.values_mut() {
                if refresh_token_hash.is_some_and(|h| h == hash)
                    || (user_id == Some(sess.user_id)
                        && device_id.is_some_and(|d| d == sess.device_id))
                {
                    *revoked = true;
                }
            }
            Ok(())
        }

        async fn list_user_devices(&self, user_id: Uuid) -> AppResult<Vec<UserDeviceDto>> {
            let guard = self.inner.lock().expect("lock");
            Ok(guard
                .devices
                .values()
                .filter(|d| d.user_id == user_id)
                .cloned()
                .collect())
        }

        async fn revoke_device(&self, user_id: Uuid, device_id: &str) -> AppResult<bool> {
            let mut guard = self.inner.lock().expect("lock");
            for (sess, _, revoked) in guard.sessions.values_mut() {
                if sess.user_id == user_id && sess.device_id == device_id {
                    *revoked = true;
                }
            }
            Ok(guard
                .devices
                .remove(&(user_id, device_id.to_string()))
                .is_some())
        }
    }

    fn test_jwt_cfg() -> JwtConfig {
        JwtConfig {
            access_secret: SecretString::from("test_access_secret_at_least_32_characters_long"),
            refresh_secret: SecretString::from("test_refresh_secret_at_least_32_characters_long"),
            access_ttl_secs: 900,
            refresh_ttl_secs: 86_400,
        }
    }

    #[tokio::test]
    async fn registers_logs_in_rotates_refresh_and_revokes_device() {
        let store = MockAuthStore::default();
        let jwt = test_jwt_cfg();

        let registered = register(
            &store,
            &jwt,
            RegisterInput {
                email: "Reader@Yomiri.App".to_string(),
                password: "StrongPassword123".to_string(),
                display_name: Some("Hary".to_string()),
                device_id: "dev-win-1".to_string(),
                device_name: "Laptop Windows".to_string(),
                platform: ClientPlatform::Desktop,
            },
        )
        .await
        .expect("register");
        assert_eq!(registered.user.email, "reader@yomiri.app");
        assert_eq!(registered.user.display_name, "Hary");

        let logged = login(
            &store,
            &jwt,
            LoginInput {
                email: "reader@yomiri.app".to_string(),
                password: "StrongPassword123".to_string(),
                device_id: "dev-win-1".to_string(),
                device_name: "Laptop Windows".to_string(),
                platform: ClientPlatform::Desktop,
            },
        )
        .await
        .expect("login");

        let rotated = refresh_tokens(
            &store,
            &jwt,
            RefreshInput {
                refresh_token: logged.refresh_token.clone(),
                device_id: "dev-win-1".to_string(),
            },
        )
        .await
        .expect("refresh");
        assert_ne!(rotated.refresh_token, logged.refresh_token);

        // Old refresh token must no longer be accepted after rotation
        let replay_err = refresh_tokens(
            &store,
            &jwt,
            RefreshInput {
                refresh_token: logged.refresh_token,
                device_id: "dev-win-1".to_string(),
            },
        )
        .await
        .expect_err("old token must fail");
        assert_eq!(replay_err.reason, ErrorReason::Unauthorized);

        let devices = list_devices(&store, registered.user.id, Some("dev-win-1"))
            .await
            .expect("list devices");
        assert_eq!(devices.len(), 1);
        assert!(devices[0].is_current);

        revoke_device(&store, registered.user.id, "dev-win-1")
            .await
            .expect("revoke");
        let after_revoke = list_devices(&store, registered.user.id, None)
            .await
            .expect("list after revoke");
        assert!(after_revoke.is_empty());
    }

    #[tokio::test]
    async fn otp_rejects_wrong_codes_and_replays_for_all_purposes() {
        let cache = HybridCache::from_config(&UpstashConfig {
            rest_url: None,
            rest_token: None,
        })
        .unwrap();
        let email = "reader@example.invalid";
        for purpose in [
            OtpPurpose::VerifyEmail,
            OtpPurpose::LoginOtp,
            OtpPurpose::ResetPassword,
        ] {
            let key = format!("otp:{}:{email}", purpose.as_str());
            cache
                .set_str(&key, &sha256_hex("123456"), OTP_TTL_SECS)
                .await
                .unwrap();
            assert!(claim_otp(&cache, email, purpose, "654321").await.is_err());
            claim_otp(&cache, email, purpose, "123456").await.unwrap();
            assert!(claim_otp(&cache, email, purpose, "123456").await.is_err());
        }
    }
}
