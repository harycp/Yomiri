//! Shared infrastructure constants across `yomiri-server`.

pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8787";
pub const DEFAULT_SMTP_HOST: &str = "smtp.gmail.com";
pub const DEFAULT_SMTP_PORT: u16 = 465;
pub const DEFAULT_CLOUDINARY_FOLDER: &str = "yomiri/covers";
pub const DEFAULT_R2_BUCKET: &str = "yomiri-books";
pub const DEFAULT_R2_PRESIGN_TTL_SECS: u64 = 900;
pub const DEFAULT_JWT_ACCESS_TTL_SECS: i64 = 900;
pub const DEFAULT_JWT_REFRESH_TTL_SECS: i64 = 2_592_000;

pub const HEADER_CORRELATION_ID: &str = "x-correlation-id";
pub const MAX_CORRELATION_ID_LEN: usize = 64;

pub const EXTERNAL_HTTP_TIMEOUT_SECS: u64 = 15;
pub const OTP_TTL_SECS: u64 = 600;
pub const OTP_HOURLY_RATE_LIMIT: i64 = 5;
pub const OTP_RATE_WINDOW_SECS: i64 = 3_600;
pub const KINDLE_DAILY_RATE_LIMIT: i64 = 10;
pub const KINDLE_RATE_WINDOW_SECS: i64 = 86_400;
pub const METADATA_CACHE_TTL_SECS: u64 = 604_800;
pub const MAX_COVER_IMAGE_BYTES: u32 = 5 * 1024 * 1024;
pub const MAX_KINDLE_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024;
pub const CLOUDINARY_API_BASE_URL: &str = "https://api.cloudinary.com/v1_1";
