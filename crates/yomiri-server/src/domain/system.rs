//! Health & readiness domain DTOs.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub service: String,
    pub version: String,
    pub status: String,
    pub auth_mode: String,
    pub media_storage: String,
    pub binary_storage: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessStatus {
    pub database_configured: bool,
    pub database_connected: bool,
    pub cache_l1_ready: bool,
    pub cache_l2_configured: bool,
    pub cloudinary_configured: bool,
    pub r2_configured: bool,
    pub smtp_configured: bool,
}
