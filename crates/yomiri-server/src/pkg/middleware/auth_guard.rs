//! Bearer JWT extraction & verification guard for protected endpoints.

use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use uuid::Uuid;

use crate::{
    AppState,
    pkg::{
        error::{AppError, ErrorReason},
        security::jwt::verify_access_token,
    },
};

#[derive(Debug, Clone)]
pub struct AuthUserContext {
    pub user_id: Uuid,
    pub email: String,
    pub device_id: Option<String>,
}

impl FromRequestParts<AppState> for AuthUserContext {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                AppError::unauthorized(
                    ErrorReason::Unauthorized,
                    "Header Authorization Bearer wajib disertakan",
                )
            })?;

        let token = auth_header.strip_prefix("Bearer ").ok_or_else(|| {
            AppError::unauthorized(
                ErrorReason::Unauthorized,
                "Format Authorization harus 'Bearer <token>'",
            )
        })?;

        let claims = verify_access_token(token, &state.config.jwt.access_secret)?;
        let user_id = Uuid::parse_str(&claims.sub).map_err(|_| {
            AppError::unauthorized(ErrorReason::Unauthorized, "Subject token tidak valid")
        })?;

        let header_device = parts
            .headers
            .get("x-device-id")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToString::to_string);

        Ok(Self {
            user_id,
            email: claims.email,
            device_id: claims.device_id.or(header_device),
        })
    }
}
