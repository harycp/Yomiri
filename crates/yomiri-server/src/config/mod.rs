//! Typed runtime configuration loaded from environment variables.
//! Sensitive credentials are wrapped in `secrecy::SecretString` so they never leak into logs.

use std::env;

use secrecy::SecretString;

use crate::pkg::constants::{
    DEFAULT_BIND_ADDR, DEFAULT_CLOUDINARY_FOLDER, DEFAULT_JWT_ACCESS_TTL_SECS,
    DEFAULT_JWT_REFRESH_TTL_SECS, DEFAULT_R2_BUCKET, DEFAULT_SMTP_HOST, DEFAULT_SMTP_PORT,
};

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: String,
    pub environment: String,
    pub database_url: Option<SecretString>,
    pub jwt: JwtConfig,
    pub redis: UpstashConfig,
    pub smtp: SmtpConfig,
    pub cloudinary: CloudinaryConfig,
    pub r2: R2Config,
}

#[derive(Debug, Clone)]
pub struct JwtConfig {
    pub access_secret: SecretString,
    pub refresh_secret: SecretString,
    pub access_ttl_secs: i64,
    pub refresh_ttl_secs: i64,
}

#[derive(Debug, Clone)]
pub struct UpstashConfig {
    pub rest_url: Option<String>,
    pub rest_token: Option<SecretString>,
}

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub app_password: Option<SecretString>,
}

#[derive(Debug, Clone)]
pub struct CloudinaryConfig {
    pub cloud_name: Option<String>,
    pub api_key: Option<String>,
    pub api_secret: Option<SecretString>,
    pub upload_folder: String,
}

#[derive(Debug, Clone)]
pub struct R2Config {
    pub account_id: Option<String>,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<SecretString>,
    pub bucket: String,
    pub endpoint: Option<String>,
}

impl AppConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let account_id = env_non_empty("R2_ACCOUNT_ID");
        let explicit_endpoint = env_non_empty("R2_ENDPOINT");
        let endpoint = explicit_endpoint.or_else(|| {
            account_id
                .as_ref()
                .map(|id| format!("https://{id}.r2.cloudflarestorage.com"))
        });

        Self {
            bind_addr: env_non_empty("SERVER_BIND_ADDR")
                .unwrap_or_else(|| DEFAULT_BIND_ADDR.to_string()),
            environment: env_non_empty("APP_ENV").unwrap_or_else(|| "development".to_string()),
            database_url: env_secret("DATABASE_URL"),
            jwt: JwtConfig {
                access_secret: env_secret("JWT_ACCESS_SECRET").unwrap_or_else(|| {
                    SecretString::from("dev_only_access_secret_replace_in_prod")
                }),
                refresh_secret: env_secret("JWT_REFRESH_SECRET").unwrap_or_else(|| {
                    SecretString::from("dev_only_refresh_secret_replace_in_prod")
                }),
                access_ttl_secs: env_parse("JWT_ACCESS_TTL_SECONDS", DEFAULT_JWT_ACCESS_TTL_SECS),
                refresh_ttl_secs: env_parse(
                    "JWT_REFRESH_TTL_SECONDS",
                    DEFAULT_JWT_REFRESH_TTL_SECS,
                ),
            },
            redis: UpstashConfig {
                rest_url: env_non_empty("UPSTASH_REDIS_REST_URL"),
                rest_token: env_secret("UPSTASH_REDIS_REST_TOKEN"),
            },
            smtp: SmtpConfig {
                host: env_non_empty("GMAIL_SMTP_HOST")
                    .unwrap_or_else(|| DEFAULT_SMTP_HOST.to_string()),
                port: env_parse("GMAIL_SMTP_PORT", DEFAULT_SMTP_PORT),
                username: env_non_empty("GMAIL_SMTP_USER"),
                app_password: env_secret("GMAIL_SMTP_APP_PASSWORD"),
            },
            cloudinary: CloudinaryConfig {
                cloud_name: env_non_empty("CLOUDINARY_CLOUD_NAME"),
                api_key: env_non_empty("CLOUDINARY_API_KEY"),
                api_secret: env_secret("CLOUDINARY_API_SECRET"),
                upload_folder: env_non_empty("CLOUDINARY_UPLOAD_FOLDER")
                    .unwrap_or_else(|| DEFAULT_CLOUDINARY_FOLDER.to_string()),
            },
            r2: R2Config {
                account_id,
                access_key_id: env_non_empty("R2_ACCESS_KEY_ID"),
                secret_access_key: env_secret("R2_SECRET_ACCESS_KEY"),
                bucket: env_non_empty("R2_BUCKET").unwrap_or_else(|| DEFAULT_R2_BUCKET.to_string()),
                endpoint,
            },
        }
    }
}

fn env_non_empty(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|val| val.trim().to_string())
        .filter(|val| !val.is_empty())
}

fn env_secret(key: &str) -> Option<SecretString> {
    env_non_empty(key).map(SecretString::from)
}

fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> T {
    env_non_empty(key)
        .and_then(|val| val.parse::<T>().ok())
        .unwrap_or(default)
}
