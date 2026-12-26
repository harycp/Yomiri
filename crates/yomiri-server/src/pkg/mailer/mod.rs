//! Framework-agnostic `MailerPort` abstraction with Gmail SMTP and Console dev adapters.

pub mod console;
mod otp;
pub mod smtp;

use std::future::Future;

use crate::{config::SmtpConfig, domain::auth::OtpPurpose, pkg::error::AppResult};

pub use console::ConsoleMailer;
pub use smtp::SmtpMailer;

pub trait MailerPort: Send + Sync + Clone + 'static {
    fn send_otp(
        &self,
        to_email: &str,
        otp_code: &str,
        purpose: OtpPurpose,
    ) -> impl Future<Output = AppResult<()>> + Send;

    fn send_attachment(
        &self,
        to_email: &str,
        filename: &str,
        mime_type: &str,
        file_bytes: Vec<u8>,
    ) -> impl Future<Output = AppResult<()>> + Send;
}

#[derive(Clone)]
pub enum AppMailer {
    Smtp(SmtpMailer),
    Console(ConsoleMailer),
}

impl AppMailer {
    #[must_use]
    pub fn from_config(cfg: &SmtpConfig) -> Self {
        let smtp = SmtpMailer::from_config(cfg);
        if smtp.is_configured() {
            Self::Smtp(smtp)
        } else {
            Self::Console(ConsoleMailer)
        }
    }

    #[must_use]
    pub fn is_smtp_configured(&self) -> bool {
        matches!(self, Self::Smtp(_))
    }
}

impl MailerPort for AppMailer {
    async fn send_otp(&self, to_email: &str, otp_code: &str, purpose: OtpPurpose) -> AppResult<()> {
        match self {
            Self::Smtp(mailer) => mailer.send_otp(to_email, otp_code, purpose).await,
            Self::Console(mailer) => mailer.send_otp(to_email, otp_code, purpose.as_str()).await,
        }
    }

    async fn send_attachment(
        &self,
        to_email: &str,
        filename: &str,
        mime_type: &str,
        file_bytes: Vec<u8>,
    ) -> AppResult<()> {
        match self {
            Self::Smtp(mailer) => {
                mailer
                    .send_attachment(to_email, filename, mime_type, file_bytes)
                    .await
            }
            Self::Console(mailer) => {
                mailer
                    .send_attachment(to_email, filename, mime_type, file_bytes.len())
                    .await
            }
        }
    }
}
