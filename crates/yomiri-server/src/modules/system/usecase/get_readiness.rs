//! Pure readiness snapshot usecase reporting configured free-tier providers.

use crate::domain::system::ReadinessStatus;

#[derive(Debug, Clone, Copy)]
pub struct ReadinessSnapshot {
    pub database_configured: bool,
    pub database_connected: bool,
    pub cache_l2_configured: bool,
    pub cloudinary_configured: bool,
    pub r2_configured: bool,
    pub smtp_configured: bool,
}

#[must_use]
pub fn execute(snapshot: ReadinessSnapshot) -> ReadinessStatus {
    ReadinessStatus {
        database_configured: snapshot.database_configured,
        database_connected: snapshot.database_connected,
        cache_l1_ready: true,
        cache_l2_configured: snapshot.cache_l2_configured,
        cloudinary_configured: snapshot.cloudinary_configured,
        r2_configured: snapshot.r2_configured,
        smtp_configured: snapshot.smtp_configured,
    }
}
