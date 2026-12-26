//! Manual personal sync and SMTP delivery.

use chrono::Utc;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use std::{fs, path::Path, sync::Arc};
use tauri::{AppHandle, Emitter};
use yomiri_models::{
    SendToKindleMode, SendToKindlePayload, SendToKindleResult, SyncConfig, SyncProviderKind,
    SyncReport,
};
use yomiri_storage::StorageEngine;

use crate::{keyring_vault, session::resolve_book_vault_path};

const MAX_KINDLE_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024;

pub struct SyncManager {
    pub storage: Arc<StorageEngine>,
    single_flight: Arc<tokio::sync::Mutex<()>>,
}

impl SyncManager {
    #[must_use]
    pub fn new(storage: Arc<StorageEngine>) -> Self {
        Self {
            storage,
            single_flight: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn pause_for_restore(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, String> {
        self.single_flight
            .try_lock()
            .map_err(|_| "Tunggu sinkronisasi selesai sebelum memulihkan pustaka.".to_owned())
    }

    pub async fn trigger_sync(
        &self,
        app: Option<&AppHandle>,
        policy: &crate::Permissions,
    ) -> Result<SyncReport, String> {
        let _guard = self.single_flight.lock().await;

        let mut config = self.storage.get_sync_config().map_err(|e| e.to_string())?;
        if config.provider == SyncProviderKind::None {
            return Ok(SyncReport {
                status_message: "Sinkronisasi belum diaktifkan".to_string(),
                ..Default::default()
            });
        }

        let secrets = keyring_vault::load_sync_secrets();
        let result = {
            let work = async {
                yomiri_sync::run_sync_cycle(&self.storage, &config, &secrets)
                    .await
                    .map_err(|e| e.to_string())
            };
            if config.provider == SyncProviderKind::LocalFolder {
                work.await
            } else {
                policy.run(crate::Feature::Sync, work).await
            }
        };
        match result {
            Ok(report) => {
                config.last_sync_at = report.synced_at.or_else(|| Some(Utc::now()));
                config.last_sync_status = report.status_message.clone();
                config.last_error = None;
                config.needs_reauth = false;
                let _ = self.storage.save_sync_config(&config);
                emit_sync_event(app, &config, Some(&report));
                Ok(report)
            }
            Err(err) => {
                let msg = err.to_string();
                config.last_error = Some(msg.clone());
                config.last_sync_status = "Sinkronisasi gagal".to_string();

                let _ = self.storage.save_sync_config(&config);
                emit_sync_event(app, &config, None);
                Err(msg)
            }
        }
    }

    pub async fn send_to_kindle(
        &self,
        payload: SendToKindlePayload,
        save_default_email: bool,
    ) -> Result<SendToKindleResult, String> {
        let recipient = payload.recipient_email.trim().to_ascii_lowercase();
        if !is_kindle_address(&recipient) {
            return Err("Alamat email Kindle tujuan tidak valid".to_string());
        }

        let book = self
            .storage
            .get_book(&payload.book_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Buku tidak ditemukan di pustaka".to_string())?;

        let local_path =
            resolve_book_vault_path(&self.storage, &book.id).map_err(|e| e.to_string())?;
        let bytes = fs::read(&local_path)
            .map_err(|e| format!("Gagal membaca berkas buku dari vault: {e}"))?;
        if bytes.is_empty() || bytes.len() > MAX_KINDLE_ATTACHMENT_BYTES {
            return Err(
                "Ukuran berkas melebihi batas pengiriman 50 MB Amazon Send-to-Kindle".to_string(),
            );
        }

        let ext = book.format.as_str();
        let filename = format!("{}.{ext}", sanitize_attachment_stem(&book.title));
        let mime_type = mime_for_book_ext(ext);

        match payload.mode {
            SendToKindleMode::PersonalSmtp => {
                let cfg = self.storage.get_sync_config().map_err(|e| e.to_string())?;
                let sender = cfg.smtp_email.trim().to_string();
                if !is_valid_email(&sender) {
                    return Err(
                        "Alamat email pengirim SMTP Pribadi belum diatur di menu Penyimpanan"
                            .to_string(),
                    );
                }
                let secrets = keyring_vault::load_sync_secrets();
                let password = secrets.smtp_app_password.ok_or_else(|| {
                    "App Password Gmail / SMTP belum disimpan di OS Keyring (Penyimpanan)"
                        .to_string()
                })?;

                send_personal_smtp_mail(
                    &sender,
                    &password,
                    &recipient,
                    &book.title,
                    &filename,
                    mime_type,
                    bytes,
                )
                .await?;
            }
        }

        if save_default_email
            && let Ok(mut settings) = self.storage.get_settings()
            && settings.kindle_email != recipient
        {
            settings.kindle_email = recipient.clone();
            settings.updated_at = Utc::now();
            let _ = self.storage.save_settings(&settings);
        }

        Ok(SendToKindleResult {
            ok: true,
            recipient_email: recipient.clone(),
            message: format!("Buku '{}' berhasil dikirim ke {recipient}", book.title),
        })
    }
}

async fn send_personal_smtp_mail(
    sender_email: &str,
    app_password: &str,
    recipient_email: &str,
    book_title: &str,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let smtp_host = infer_smtp_host(sender_email);
    let content_type: ContentType = mime_type
        .parse()
        .unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("valid mime"));

    let from_mb = sender_email
        .parse()
        .map_err(|e| format!("Alamat pengirim tidak valid: {e}"))?;
    let to_mb = recipient_email
        .parse()
        .map_err(|e| format!("Alamat penerima tidak valid: {e}"))?;

    let email = Message::builder()
        .from(from_mb)
        .to(to_mb)
        .subject(format!("Yomiri: {book_title}"))
        .multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(format!(
                    "Dikirim dari Yomiri untuk dibaca di Kindle ({filename})."
                )))
                .singlepart(Attachment::new(filename.to_string()).body(bytes, content_type)),
        )
        .map_err(|e| format!("Gagal menyusun email Kindle: {e}"))?;

    let creds = Credentials::new(sender_email.to_string(), app_password.to_string());
    let mailer = AsyncSmtpTransport::<Tokio1Executor>::relay(smtp_host)
        .map_err(|e| format!("Gagal menghubungkan relay SMTP ({smtp_host}): {e}"))?
        .credentials(creds)
        .build();

    mailer
        .send(email)
        .await
        .map_err(|e| format!("Pengiriman SMTP gagal: {e}"))?;
    Ok(())
}

fn infer_smtp_host(email: &str) -> &'static str {
    let domain = email.split('@').nth(1).unwrap_or("").to_ascii_lowercase();
    if domain.contains("outlook.") || domain.contains("hotmail.") || domain.contains("live.") {
        "smtp-mail.outlook.com"
    } else if domain.contains("yahoo.") {
        "smtp.mail.yahoo.com"
    } else if domain.contains("qq.com") {
        "smtp.qq.com"
    } else if domain.contains("163.com") {
        "smtp.163.com"
    } else {
        "smtp.gmail.com"
    }
}

fn is_kindle_address(raw: &str) -> bool {
    is_valid_email(raw)
        && !raw.contains(char::is_whitespace)
        && matches!(
            raw.split_once('@'),
            Some((_, "kindle.com" | "free.kindle.com"))
        )
}

fn is_valid_email(raw: &str) -> bool {
    let mut parts = raw.split('@');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(local), Some(domain), None) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        _ => false,
    }
}

fn sanitize_attachment_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(56)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "yomiri-book".to_string()
    } else {
        trimmed.to_string()
    }
}

fn mime_for_book_ext(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "epub" => "application/epub+zip",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "mobi" => "application/x-mobipocket-ebook",
        _ => "application/octet-stream",
    }
}

fn emit_sync_event(app: Option<&AppHandle>, config: &SyncConfig, report: Option<&SyncReport>) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "yomiri://sync-updated",
            serde_json::json!({
                "provider": config.provider,
                "lastSyncAt": config.last_sync_at,
                "lastSyncStatus": config.last_sync_status,
                "lastError": config.last_error,
                "needsReauth": config.needs_reauth,
                "report": report,
            }),
        );
    }
}

/// Ensures path is checked synchronously without leaving compiler warnings.
#[allow(dead_code)]
fn _check_path(_p: &Path) {}

#[cfg(test)]
mod tests {
    #[test]
    fn kindle_destinations_only() {
        use super::is_kindle_address;
        for address in ["reader@kindle.com", "reader@free.kindle.com"] {
            assert!(is_kindle_address(address));
        }
        for address in [
            "@kindle.com",
            "someone@example.org",
            "name@kindle.com.other",
            "a@b@kindle.com",
            "a b@kindle.com",
        ] {
            assert!(!is_kindle_address(address));
        }
    }
}
