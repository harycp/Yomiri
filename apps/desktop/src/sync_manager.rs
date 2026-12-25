//! Single-flight sync orchestrator, background startup/book-close/periodic scheduler,
//! JWT token refresh guard, deep-link deduplication, and Send-to-Kindle delivery (Gateway & SMTP).

use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use base64::Engine as _;
use chrono::Utc;
use yomiri_models::{
    AuthSessionStatus, AuthTokens, YomiriError, YomiriResult, RefreshTokenPayload,
    SendToKindleMode, SendToKindlePayload, SendToKindleResult, SyncConfig, SyncProviderKind,
    SyncReport,
};
use yomiri_services::{ApiGatewayConfig, YomiriApiClient, SendToKindleRequest};
use yomiri_storage::StorageEngine;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use tauri::{AppHandle, Emitter};

use crate::{keyring_vault, session::resolve_book_vault_path};

const MAX_KINDLE_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024;
const AUTH_CALLBACK_DEDUP_SECS: u64 = 5;

pub struct SyncManager {
    pub storage: Arc<StorageEngine>,
    single_flight: Arc<tokio::sync::Mutex<()>>,
    close_debounce_seq: AtomicU64,
    last_auth_callback: Mutex<Option<(String, Instant)>>,
}

impl SyncManager {
    #[must_use]
    pub fn new(storage: Arc<StorageEngine>) -> Self {
        Self {
            storage,
            single_flight: Arc::new(tokio::sync::Mutex::new(())),
            close_debounce_seq: AtomicU64::new(0),
            last_auth_callback: Mutex::new(None),
        }
    }

    pub async fn ensure_valid_gateway_token(&self, gateway_url: &str) -> YomiriResult<String> {
        let session = keyring_vault::load_auth_session().ok_or_else(|| {
            YomiriError::Unauthorized("Belum masuk ke akun yomiri Cloud".to_string())
        })?;

        let now = Utc::now().timestamp();
        if session.expires_at_unix > now + 60 {
            return Ok(session.access_token);
        }

        let device_id = self.storage.get_or_create_device_id()?;
        let api = YomiriApiClient::new(ApiGatewayConfig {
            api_base_url: gateway_url.to_string(),
        });
        match api
            .refresh_token(&RefreshTokenPayload {
                refresh_token: session.refresh_token,
                device_id,
            })
            .await
        {
            Ok(refreshed) => {
                keyring_vault::save_auth_tokens(&refreshed)?;
                if let Ok(mut cfg) = self.storage.get_sync_config()
                    && cfg.needs_reauth
                {
                    cfg.needs_reauth = false;
                    cfg.last_error = None;
                    let _ = self.storage.save_sync_config(&cfg);
                }
                Ok(refreshed.access_token)
            }
            Err(YomiriError::Unauthorized(msg)) => {
                if let Ok(mut cfg) = self.storage.get_sync_config() {
                    cfg.needs_reauth = true;
                    cfg.last_error = Some("Sesi kedaluwarsa, silakan masuk ulang".to_string());
                    let _ = self.storage.save_sync_config(&cfg);
                }
                Err(YomiriError::Unauthorized(msg))
            }
            Err(err) => Err(err),
        }
    }

    pub async fn trigger_sync(&self, app: Option<&AppHandle>) -> Result<SyncReport, String> {
        let _guard = self.single_flight.lock().await;

        let mut config = self.storage.get_sync_config().map_err(|e| e.to_string())?;
        if config.provider == SyncProviderKind::None {
            return Ok(SyncReport {
                status_message: "Sinkronisasi belum diaktifkan".to_string(),
                ..Default::default()
            });
        }

        let mut secrets = keyring_vault::load_sync_secrets();
        if config.provider == SyncProviderKind::YomiriCloud {
            match self.ensure_valid_gateway_token(&config.gateway_url).await {
                Ok(token) => {
                    secrets.access_token = Some(token);
                }
                Err(err) => {
                    let msg = err.to_string();
                    config.last_error = Some(msg.clone());
                    config.last_sync_status = "Gagal autentikasi".to_string();
                    if matches!(err, YomiriError::Unauthorized(_)) {
                        config.needs_reauth = true;
                    }
                    let _ = self.storage.save_sync_config(&config);
                    emit_sync_event(app, &config, None);
                    return Err(msg);
                }
            }
        }

        match yomiri_sync::run_sync_cycle(&self.storage, &config, &secrets).await {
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
                if matches!(err, YomiriError::Unauthorized(_)) {
                    config.needs_reauth = true;
                }
                let _ = self.storage.save_sync_config(&config);
                emit_sync_event(app, &config, None);
                Err(msg)
            }
        }
    }

    pub fn schedule_startup_sync(self: Arc<Self>, app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Ok(cfg) = self.storage.get_sync_config()
                && cfg.provider != SyncProviderKind::None
                && cfg.auto_sync_on_startup
                && !cfg.needs_reauth
            {
                let _ = self.trigger_sync(Some(&app)).await;
            }
        });
    }

    pub fn schedule_book_close_sync(self: Arc<Self>, app: AppHandle) {
        let seq = self.close_debounce_seq.fetch_add(1, Ordering::SeqCst) + 1;
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if self.close_debounce_seq.load(Ordering::SeqCst) != seq {
                return;
            }
            if let Ok(cfg) = self.storage.get_sync_config()
                && cfg.provider != SyncProviderKind::None
                && cfg.auto_sync_on_book_close
                && !cfg.needs_reauth
            {
                let _ = self.trigger_sync(Some(&app)).await;
            }
        });
    }

    pub fn spawn_periodic_loop(self: Arc<Self>, app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            loop {
                ticker.tick().await;
                if let Ok(cfg) = self.storage.get_sync_config()
                    && cfg.provider != SyncProviderKind::None
                    && cfg.auto_sync_interval_minutes > 0
                    && !cfg.needs_reauth
                {
                    let due = match cfg.last_sync_at {
                        None => true,
                        Some(last) => {
                            let elapsed = (Utc::now() - last).num_minutes();
                            elapsed >= i64::from(cfg.auto_sync_interval_minutes)
                        }
                    };
                    if due {
                        let _ = self.trigger_sync(Some(&app)).await;
                    }
                }
            }
        });
    }

    pub async fn handle_auth_callback_url(
        &self,
        raw_url: &str,
    ) -> Result<AuthSessionStatus, String> {
        let trimmed = raw_url.trim();
        if !trimmed.starts_with("yomiri://auth/callback") {
            return Err("Skema URL callback tidak dikenali".to_string());
        }

        // Deduplicate duplicate OS deep-link events within 5 seconds
        {
            let mut guard = self
                .last_auth_callback
                .lock()
                .map_err(|_| "Lock error".to_string())?;
            if let Some((prev, at)) = guard.as_ref()
                && prev == trimmed
                && at.elapsed() < Duration::from_secs(AUTH_CALLBACK_DEDUP_SECS)
            {
                return self.current_auth_status();
            }
            *guard = Some((trimmed.to_string(), Instant::now()));
        }

        let parsed = tauri::Url::parse(trimmed).map_err(|e| format!("URL tidak valid: {e}"))?;
        let mut access_token = None;
        let mut refresh_token = None;
        for (k, v) in parsed.query_pairs() {
            match k.as_ref() {
                "accessToken" | "access_token" => access_token = Some(v.to_string()),
                "refreshToken" | "refresh_token" => refresh_token = Some(v.to_string()),
                _ => {}
            }
        }
        let access =
            access_token.ok_or_else(|| "accessToken tidak ada pada callback".to_string())?;
        let refresh = refresh_token.unwrap_or_default();

        let cfg = self.storage.get_sync_config().unwrap_or_default();
        let device_id = self
            .storage
            .get_or_create_device_id()
            .unwrap_or_else(|_| "desktop".to_string());
        let api = YomiriApiClient::new(ApiGatewayConfig {
            api_base_url: cfg.gateway_url.clone(),
        });
        let user = api
            .get_me(&access, &device_id)
            .await
            .map_err(|e| e.to_string())?;
        let tokens = AuthTokens {
            access_token: access,
            refresh_token: refresh,
            expires_in_seconds: 900,
            user,
        };
        keyring_vault::save_auth_tokens(&tokens).map_err(|e| e.to_string())?;

        self.current_auth_status()
    }

    pub fn current_auth_status(&self) -> Result<AuthSessionStatus, String> {
        let cfg = self.storage.get_sync_config().unwrap_or_default();
        let device_id = self
            .storage
            .get_or_create_device_id()
            .unwrap_or_else(|_| "desktop".to_string());
        let session = keyring_vault::load_auth_session();
        Ok(AuthSessionStatus {
            authenticated: session.is_some() && !cfg.needs_reauth,
            needs_reauth: cfg.needs_reauth,
            user: session.map(|s| s.user),
            device_id,
            gateway_url: cfg.gateway_url,
        })
    }

    pub async fn send_to_kindle(
        &self,
        payload: SendToKindlePayload,
        save_default_email: bool,
    ) -> Result<SendToKindleResult, String> {
        let recipient = payload.recipient_email.trim().to_ascii_lowercase();
        if !is_valid_email(&recipient) {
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
            SendToKindleMode::Gateway => {
                let cfg = self.storage.get_sync_config().map_err(|e| e.to_string())?;
                let access_token = self
                    .ensure_valid_gateway_token(&cfg.gateway_url)
                    .await
                    .map_err(|e| e.to_string())?;
                let api = YomiriApiClient::new(ApiGatewayConfig {
                    api_base_url: cfg.gateway_url,
                });
                let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                api.send_to_kindle(
                    &access_token,
                    &SendToKindleRequest {
                        kindle_email: recipient.clone(),
                        filename,
                        mime_type: mime_type.to_string(),
                        content_base64: encoded,
                    },
                )
                .await
                .map_err(|e| e.to_string())?;
            }
            SendToKindleMode::PersonalSmtp => {
                let cfg = self.storage.get_sync_config().map_err(|e| e.to_string())?;
                let sender = cfg.smtp_email.trim().to_string();
                if !is_valid_email(&sender) {
                    return Err(
                        "Alamat email pengirim SMTP Pribadi belum diatur di menu Akun & Sync"
                            .to_string(),
                    );
                }
                let secrets = keyring_vault::load_sync_secrets();
                let password = secrets.smtp_app_password.ok_or_else(|| {
                    "App Password Gmail / SMTP belum disimpan di OS Keyring (Akun & Sync)"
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
