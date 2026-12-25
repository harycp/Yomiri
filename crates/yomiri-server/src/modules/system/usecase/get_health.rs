//! Pure liveness check usecase.

use crate::domain::system::HealthStatus;

#[must_use]
pub fn execute() -> HealthStatus {
    HealthStatus {
        service: "yomiri-server".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        status: "healthy".to_string(),
        auth_mode: "manual_jwt_argon2id".to_string(),
        media_storage: "cloudinary".to_string(),
        binary_storage: "cloudflare_r2".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_expected_service_capabilities() {
        let status = execute();
        assert_eq!(status.service, "yomiri-server");
        assert_eq!(status.auth_mode, "manual_jwt_argon2id");
        assert_eq!(status.media_storage, "cloudinary");
        assert_eq!(status.binary_storage, "cloudflare_r2");
    }
}
