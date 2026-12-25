//! Pure mail delivery domain DTOs (Send-to-Kindle & OTP notifications).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendToKindleInput {
    pub kindle_email: String,
    pub filename: String,
    pub mime_type: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendToKindleReceipt {
    pub destination: String,
    pub filename: String,
    pub remaining_daily_quota: i64,
}
