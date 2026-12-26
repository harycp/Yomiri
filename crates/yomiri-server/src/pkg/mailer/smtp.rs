//! Gmail SMTP free-tier mailer adapter backed by `lettre` + `rustls`.

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use secrecy::{ExposeSecret, SecretString};

use super::otp::OtpEmail;
use crate::{
    config::SmtpConfig,
    domain::auth::OtpPurpose,
    pkg::error::{AppError, AppResult, ErrorReason},
};

#[derive(Clone)]
struct SmtpCredentials {
    host: String,
    port: u16,
    username: String,
    app_password: SecretString,
}

#[derive(Clone)]
pub struct SmtpMailer {
    creds: Option<SmtpCredentials>,
}

impl SmtpMailer {
    #[must_use]
    pub fn from_config(cfg: &SmtpConfig) -> Self {
        let creds = match (&cfg.username, &cfg.app_password) {
            (Some(user), Some(pass)) => Some(SmtpCredentials {
                host: cfg.host.clone(),
                port: cfg.port,
                username: user.clone(),
                app_password: pass.clone(),
            }),
            _ => None,
        };
        Self { creds }
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.creds.is_some()
    }

    fn build_transport(creds: &SmtpCredentials) -> AppResult<AsyncSmtpTransport<Tokio1Executor>> {
        let auth = Credentials::new(
            creds.username.clone(),
            creds.app_password.expose_secret().to_string(),
        );
        AsyncSmtpTransport::<Tokio1Executor>::relay(&creds.host)
            .map_err(|err| AppError::internal(format!("SMTP relay build failed: {err}")))
            .map(|builder| builder.port(creds.port).credentials(auth).build())
    }

    pub async fn send_otp(
        &self,
        to_email: &str,
        otp_code: &str,
        purpose: OtpPurpose,
    ) -> AppResult<()> {
        let Some(creds) = &self.creds else {
            return Err(AppError::service_unavailable(
                ErrorReason::ServiceUnavailable,
                "Gmail SMTP belum dikonfigurasi pada server",
            ));
        };

        let content = OtpEmail::render(purpose, otp_code)?;
        let email = Message::builder()
            .from(
                format!("Yomiri <{}>", creds.username)
                    .parse()
                    .map_err(|err| AppError::internal(format!("Invalid SMTP sender: {err}")))?,
            )
            .to(to_email.parse().map_err(|_| {
                AppError::bad_request(
                    ErrorReason::ValidationError,
                    "Alamat email tujuan tidak valid",
                )
            })?)
            .subject(content.subject)
            .multipart(content.into_body())
            .map_err(|err| AppError::internal(format!("Email build failed: {err}")))?;

        let transport = Self::build_transport(creds)?;
        transport
            .send(email)
            .await
            .map_err(|err| AppError::internal(format!("Gmail SMTP send OTP failed: {err}")))?;
        Ok(())
    }

    pub async fn send_attachment(
        &self,
        to_email: &str,
        filename: &str,
        mime_type: &str,
        file_bytes: Vec<u8>,
    ) -> AppResult<()> {
        let Some(creds) = &self.creds else {
            return Err(AppError::service_unavailable(
                ErrorReason::ServiceUnavailable,
                "Gmail SMTP belum dikonfigurasi pada server",
            ));
        };

        let content_type = ContentType::parse(mime_type)
            .unwrap_or_else(|_| ContentType::parse("application/epub+zip").expect("valid mime"));
        let attachment = Attachment::new(filename.to_string()).body(file_bytes, content_type);

        let email = Message::builder()
            .from(
                format!("Yomiri <{}>", creds.username)
                    .parse()
                    .map_err(|err| AppError::internal(format!("Invalid SMTP sender: {err}")))?,
            )
            .to(to_email.parse().map_err(|_| {
                AppError::bad_request(
                    ErrorReason::ValidationError,
                    "Alamat email tujuan tidak valid",
                )
            })?)
            .subject(format!("Send to Kindle: {filename}"))
            .multipart(
                MultiPart::mixed()
                    .singlepart(SinglePart::plain("Dikirim melalui Yomiri.".to_string()))
                    .singlepart(attachment),
            )
            .map_err(|err| AppError::internal(format!("Attachment email build failed: {err}")))?;

        let transport = Self::build_transport(creds)?;
        transport.send(email).await.map_err(|err| {
            AppError::internal(format!("Gmail SMTP send attachment failed: {err}"))
        })?;
        Ok(())
    }
}
