//! Send-to-Kindle pure usecase: validates payload, enforces daily quota via `CachePort`, and sends attachment.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use uuid::Uuid;

use crate::{
    domain::mail::{SendToKindleInput, SendToKindleReceipt},
    pkg::{
        cache::CachePort,
        constants::{
            KINDLE_DAILY_RATE_LIMIT, KINDLE_RATE_WINDOW_SECS, MAX_KINDLE_ATTACHMENT_BYTES,
        },
        error::{AppError, AppResult, ErrorReason, FieldViolation},
        mailer::MailerPort,
    },
};

pub async fn execute<C: CachePort, M: MailerPort>(
    cache: &C,
    mailer: &M,
    user_id: Uuid,
    input: SendToKindleInput,
) -> AppResult<SendToKindleReceipt> {
    let destination = input.kindle_email.trim().to_ascii_lowercase();
    let filename = sanitize_filename(&input.filename);

    let mut violations = Vec::new();
    if !is_valid_email(&destination) {
        violations.push(FieldViolation::new(
            "kindleEmail",
            "Format alamat email Kindle tidak valid",
        ));
    }
    if filename.is_empty() {
        violations.push(FieldViolation::new(
            "filename",
            "Nama berkas lampiran tidak boleh kosong",
        ));
    }
    if input.content_base64.trim().is_empty() {
        violations.push(FieldViolation::new(
            "contentBase64",
            "Konten berkas lampiran wajib disertakan",
        ));
    }
    if !violations.is_empty() {
        return Err(AppError::validation(violations));
    }

    let decoded = BASE64_STANDARD
        .decode(input.content_base64.trim())
        .map_err(|_| {
            AppError::validation(vec![FieldViolation::new(
                "contentBase64",
                "Payload base64 tidak valid",
            )])
        })?;

    if decoded.len() > MAX_KINDLE_ATTACHMENT_BYTES {
        return Err(AppError::bad_request(
            ErrorReason::PayloadTooLarge,
            "Ukuran lampiran melebihi batas maksimum 20 MB",
        ));
    }

    let rate_key = format!("rl:kindle:{user_id}");
    let (allowed, remaining) = cache
        .check_rate_limit(&rate_key, KINDLE_DAILY_RATE_LIMIT, KINDLE_RATE_WINDOW_SECS)
        .await?;
    if !allowed {
        return Err(AppError::rate_limited(
            "Batas harian Send-to-Kindle telah tercapai. Silakan coba lagi besok.",
        ));
    }

    mailer
        .send_attachment(&destination, &filename, &input.mime_type, decoded)
        .await?;

    Ok(SendToKindleReceipt {
        destination,
        filename,
        remaining_daily_quota: remaining,
    })
}

fn sanitize_filename(raw: &str) -> String {
    raw.trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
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
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };

    use super::*;

    #[derive(Clone, Default)]
    struct CountingCache {
        count: Arc<AtomicI64>,
    }

    impl CachePort for CountingCache {
        async fn get_str(&self, _key: &str) -> AppResult<Option<String>> {
            Ok(None)
        }

        async fn set_str(&self, _key: &str, _value: &str, _ttl_secs: u64) -> AppResult<()> {
            Ok(())
        }

        async fn check_rate_limit(
            &self,
            _key: &str,
            limit: i64,
            _window_secs: i64,
        ) -> AppResult<(bool, i64)> {
            let next = self.count.fetch_add(1, Ordering::SeqCst) + 1;
            Ok((next <= limit, (limit - next).max(0)))
        }
    }

    #[derive(Clone, Default)]
    struct StubMailer;

    impl MailerPort for StubMailer {
        async fn send_otp(
            &self,
            _to: &str,
            _otp: &str,
            _purpose: crate::domain::auth::OtpPurpose,
        ) -> AppResult<()> {
            Ok(())
        }

        async fn send_attachment(
            &self,
            _to: &str,
            _filename: &str,
            _mime: &str,
            _bytes: Vec<u8>,
        ) -> AppResult<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn sanitizes_filename_and_decrements_daily_quota() {
        let cache = CountingCache::default();
        let mailer = StubMailer;
        let receipt = execute(
            &cache,
            &mailer,
            Uuid::now_v7(),
            SendToKindleInput {
                kindle_email: "Reader@kindle.com".to_string(),
                filename: "../../books/dune.epub".to_string(),
                mime_type: "application/epub+zip".to_string(),
                content_base64: BASE64_STANDARD.encode(b"epub-bytes"),
            },
        )
        .await
        .expect("should send");

        assert_eq!(receipt.destination, "reader@kindle.com");
        assert_eq!(receipt.filename, "dune.epub");
        assert_eq!(receipt.remaining_daily_quota, KINDLE_DAILY_RATE_LIMIT - 1);
    }

    #[tokio::test]
    async fn rejects_invalid_base64() {
        let cache = CountingCache::default();
        let mailer = StubMailer;
        let err = execute(
            &cache,
            &mailer,
            Uuid::now_v7(),
            SendToKindleInput {
                kindle_email: "reader@kindle.com".to_string(),
                filename: "book.epub".to_string(),
                mime_type: "application/epub+zip".to_string(),
                content_base64: "%%%not-base64%%%".to_string(),
            },
        )
        .await
        .expect_err("must reject invalid base64");

        assert_eq!(err.reason, ErrorReason::ValidationError);
    }
}
