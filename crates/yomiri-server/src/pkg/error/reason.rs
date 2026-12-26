//! Canonical machine-readable status & error reason codes shared with all yomiri clients.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuccessReason {
    Ok,
    Created,
}

impl SuccessReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Created => "CREATED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorReason {
    // Generic & Infrastructure
    ValidationError,
    InvalidCredentials,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    RateLimitExceeded,
    ServiceUnavailable,
    InternalError,

    // Auth & OTP
    EmailAlreadyRegistered,
    InvalidOrExpiredOtp,
    WeakPassword,

    // Media & Storage
    CloudinaryNotConfigured,
    B2NotConfigured,
    UnsupportedImageFormat,
    PayloadTooLarge,
}

impl ErrorReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ValidationError => "VALIDATION_ERROR",
            Self::InvalidCredentials => "INVALID_CREDENTIALS",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::Forbidden => "FORBIDDEN",
            Self::NotFound => "NOT_FOUND",
            Self::Conflict => "CONFLICT",
            Self::RateLimitExceeded => "RATE_LIMIT_EXCEEDED",
            Self::ServiceUnavailable => "SERVICE_UNAVAILABLE",
            Self::InternalError => "INTERNAL_ERROR",
            Self::EmailAlreadyRegistered => "EMAIL_ALREADY_REGISTERED",
            Self::InvalidOrExpiredOtp => "INVALID_OR_EXPIRED_OTP",
            Self::WeakPassword => "WEAK_PASSWORD",
            Self::CloudinaryNotConfigured => "CLOUDINARY_NOT_CONFIGURED",
            Self::B2NotConfigured => "B2_NOT_CONFIGURED",
            Self::UnsupportedImageFormat => "UNSUPPORTED_IMAGE_FORMAT",
            Self::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
        }
    }
}
