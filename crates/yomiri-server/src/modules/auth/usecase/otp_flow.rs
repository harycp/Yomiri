//! 6-digit OTP generation, rate-limiting, cache storage, and Gmail SMTP dispatch usecase.

use crate::{
    domain::auth::{OtpDispatchedResponse, SendOtpInput},
    pkg::{
        cache::CachePort,
        constants::{OTP_HOURLY_RATE_LIMIT, OTP_RATE_WINDOW_SECS, OTP_TTL_SECS},
        error::{AppError, AppResult, FieldViolation},
        mailer::MailerPort,
        security::otp::{generate_numeric_otp, sha256_hex},
    },
};

pub async fn send_otp<C: CachePort, M: MailerPort>(
    cache: &C,
    mailer: &M,
    input: SendOtpInput,
) -> AppResult<OtpDispatchedResponse> {
    let email = input.email.trim().to_ascii_lowercase();
    if !is_valid_email(&email) {
        return Err(AppError::validation(vec![FieldViolation::new(
            "email",
            "Format alamat email tidak valid",
        )]));
    }

    let rate_key = format!("rl:otp:{}:{}", input.purpose.as_str(), email);
    let (allowed, _remaining) = cache
        .check_rate_limit(&rate_key, OTP_HOURLY_RATE_LIMIT, OTP_RATE_WINDOW_SECS)
        .await?;
    if !allowed {
        return Err(AppError::rate_limited(
            "Batas permintaan kode OTP per jam tercapai. Silakan coba lagi nanti.",
        ));
    }

    let otp_code = generate_numeric_otp();
    let otp_hash = sha256_hex(&otp_code);
    let cache_key = format!("otp:{}:{}", input.purpose.as_str(), email);
    cache.set_str(&cache_key, &otp_hash, OTP_TTL_SECS).await?;

    mailer.send_otp(&email, &otp_code, input.purpose).await?;

    Ok(OtpDispatchedResponse {
        email,
        purpose: input.purpose,
        expires_in_seconds: OTP_TTL_SECS,
    })
}

fn is_valid_email(email: &str) -> bool {
    let mut parts = email.split('@');
    let Some(local) = parts.next() else {
        return false;
    };
    let Some(domain) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use super::*;
    use crate::{domain::auth::OtpPurpose, pkg::error::ErrorReason};

    #[derive(Clone, Default)]
    struct MockCache {
        entries: Arc<Mutex<HashMap<String, String>>>,
        counts: Arc<Mutex<HashMap<String, i64>>>,
    }

    impl CachePort for MockCache {
        async fn get_str(&self, key: &str) -> AppResult<Option<String>> {
            Ok(self.entries.lock().expect("lock").get(key).cloned())
        }

        async fn set_str(&self, key: &str, value: &str, _ttl_secs: u64) -> AppResult<()> {
            self.entries
                .lock()
                .expect("lock")
                .insert(key.to_string(), value.to_string());
            Ok(())
        }

        async fn check_rate_limit(
            &self,
            key: &str,
            limit: i64,
            _window_secs: i64,
        ) -> AppResult<(bool, i64)> {
            let mut guard = self.counts.lock().expect("lock");
            let count = guard.entry(key.to_string()).or_insert(0);
            *count += 1;
            Ok((*count <= limit, (limit - *count).max(0)))
        }
    }

    #[derive(Clone, Default)]
    struct MockMailer {
        sent: Arc<Mutex<Vec<(String, String, String)>>>,
    }

    impl MailerPort for MockMailer {
        async fn send_otp(
            &self,
            to_email: &str,
            otp_code: &str,
            purpose: crate::domain::auth::OtpPurpose,
        ) -> AppResult<()> {
            self.sent.lock().expect("lock").push((
                to_email.to_string(),
                otp_code.to_string(),
                purpose.as_str().to_string(),
            ));
            Ok(())
        }

        async fn send_attachment(
            &self,
            _to_email: &str,
            _filename: &str,
            _mime_type: &str,
            _file_bytes: Vec<u8>,
        ) -> AppResult<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn stores_hashed_otp_and_enforces_hourly_rate_limit() {
        let cache = MockCache::default();
        let mailer = MockMailer::default();

        for _ in 0..OTP_HOURLY_RATE_LIMIT {
            let res = send_otp(
                &cache,
                &mailer,
                SendOtpInput {
                    email: "Reader@Yomiri.App".to_string(),
                    purpose: OtpPurpose::VerifyEmail,
                },
            )
            .await
            .expect("otp should succeed within limit");
            assert_eq!(res.email, "reader@yomiri.app");
            assert_eq!(res.expires_in_seconds, OTP_TTL_SECS);
        }

        let stored_hash = cache
            .get_str("otp:verify_email:reader@yomiri.app")
            .await
            .expect("get")
            .expect("hash must be cached");
        assert_eq!(stored_hash.len(), 64);

        {
            let sent = mailer.sent.lock().expect("lock");
            assert_eq!(sent.len(), OTP_HOURLY_RATE_LIMIT as usize);
            let last_code = &sent.last().expect("last").1;
            assert_eq!(sha256_hex(last_code), stored_hash);
        }

        let err = send_otp(
            &cache,
            &mailer,
            SendOtpInput {
                email: "reader@yomiri.app".to_string(),
                purpose: OtpPurpose::VerifyEmail,
            },
        )
        .await
        .expect_err("must rate limit after hourly cap");
        assert_eq!(err.reason, ErrorReason::RateLimitExceeded);
    }

    #[tokio::test]
    async fn rejects_malformed_email() {
        let cache = MockCache::default();
        let mailer = MockMailer::default();

        let err = send_otp(
            &cache,
            &mailer,
            SendOtpInput {
                email: "not-an-email".to_string(),
                purpose: OtpPurpose::LoginOtp,
            },
        )
        .await
        .expect_err("must reject invalid email");
        assert_eq!(err.reason, ErrorReason::ValidationError);
    }
}
