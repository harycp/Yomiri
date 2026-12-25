//! Development/test console mailer adapter (logs subject/destination without leaking secrets).

use crate::pkg::error::AppResult;

#[derive(Debug, Clone, Default)]
pub struct ConsoleMailer;

impl ConsoleMailer {
    pub async fn send_otp(&self, to_email: &str, _otp_code: &str, purpose: &str) -> AppResult<()> {
        tracing::info!(
            destination = %to_email,
            purpose = %purpose,
            "[ConsoleMailer] OTP email dispatched in local development mode"
        );
        Ok(())
    }

    pub async fn send_attachment(
        &self,
        to_email: &str,
        filename: &str,
        _mime_type: &str,
        bytes_len: usize,
    ) -> AppResult<()> {
        tracing::info!(
            destination = %to_email,
            filename = %filename,
            bytes = bytes_len,
            "[ConsoleMailer] Attachment email dispatched in local development mode"
        );
        Ok(())
    }
}
