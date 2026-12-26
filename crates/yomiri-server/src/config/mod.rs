//! Typed runtime configuration loaded from environment variables.
//! Sensitive credentials are wrapped in `secrecy::SecretString` so they never leak into logs.

use std::env;

use percent_encoding::percent_decode_str;
use secrecy::{ExposeSecret, SecretString};

use crate::pkg::error::{AppError, AppResult};

use crate::pkg::constants::{
    DEFAULT_BIND_ADDR, DEFAULT_CLOUDINARY_FOLDER, DEFAULT_JWT_ACCESS_TTL_SECS,
    DEFAULT_JWT_REFRESH_TTL_SECS, DEFAULT_SMTP_HOST, DEFAULT_SMTP_PORT,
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
    pub b2: Option<B2Config>,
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
pub struct B2Config {
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: SecretString,
    pub bucket: String,
}

impl B2Config {
    fn load(read: impl Fn(&str) -> Option<String>) -> AppResult<Option<Self>> {
        let key = read("B2_ACCESS_KEY_ID");
        let secret = read("B2_SECRET_ACCESS_KEY").map(SecretString::from);
        if key.is_none() && secret.is_none() {
            return Ok(None);
        }
        let missing = || {
            AppError::internal(
                "Lengkapi B2_ACCESS_KEY_ID, B2_SECRET_ACCESS_KEY, B2_BUCKET dan B2_REGION",
            )
        };
        let region = read("B2_REGION").ok_or_else(missing)?;
        let bucket = read("B2_BUCKET").ok_or_else(missing)?;
        if !region
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || region == "auto"
            || !(6..=63).contains(&bucket.len())
            || !bucket
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(AppError::internal("B2_REGION atau B2_BUCKET tidak valid"));
        }
        if let Some(endpoint) = read("B2_ENDPOINT") {
            let host = endpoint
                .strip_prefix("https://")
                .unwrap_or(&endpoint)
                .trim_end_matches('/');
            if host != format!("s3.{region}.backblazeb2.com") {
                return Err(AppError::internal(
                    "B2_ENDPOINT harus sesuai dengan B2_REGION",
                ));
            }
        }
        Ok(Some(Self {
            region,
            bucket,
            access_key_id: key.ok_or_else(missing)?,
            secret_access_key: secret.ok_or_else(missing)?,
        }))
    }
}

impl CloudinaryConfig {
    fn load(read: impl Fn(&str) -> Option<String>) -> AppResult<Self> {
        let upload_folder = read("CLOUDINARY_UPLOAD_FOLDER")
            .unwrap_or_else(|| DEFAULT_CLOUDINARY_FOLDER.to_string());

        let Some(raw) = read("CLOUDINARY_URL").map(SecretString::from) else {
            return Ok(Self {
                cloud_name: read("CLOUDINARY_CLOUD_NAME"),
                api_key: read("CLOUDINARY_API_KEY"),
                api_secret: read("CLOUDINARY_API_SECRET").map(SecretString::from),
                upload_folder,
            });
        };

        // Never include the URL or parser input in diagnostics.
        let invalid = || {
            AppError::internal(
                "CLOUDINARY_URL tidak valid. Gunakan cloudinary://API_KEY:API_SECRET@CLOUD_NAME",
            )
        };
        let url = reqwest::Url::parse(raw.expose_secret()).map_err(|_| invalid())?;
        let cloud_name = url.host_str().ok_or_else(invalid)?;
        if url.scheme() != "cloudinary"
            || url.port().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
            || !cloud_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(invalid());
        }
        let decode = |value: &str| {
            percent_decode_str(value)
                .decode_utf8()
                .ok()
                .filter(|v| !v.is_empty() && !v.contains(char::is_whitespace))
                .map(|v| v.into_owned())
                .ok_or_else(invalid)
        };
        Ok(Self {
            cloud_name: Some(cloud_name.to_owned()),
            api_key: Some(decode(url.username())?),
            api_secret: Some(SecretString::from(decode(
                url.password().ok_or_else(invalid)?,
            )?)),
            upload_folder,
        })
    }
}

impl AppConfig {
    pub fn from_env() -> AppResult<Self> {
        Ok(Self {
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
            cloudinary: CloudinaryConfig::load(env_non_empty)?,
            b2: B2Config::load(env_non_empty)?,
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b2_endpoint_must_match_the_signing_region() {
        let load = |endpoint: &str| {
            B2Config::load(|key| {
                Some(
                    match key {
                        "B2_REGION" => "eu-central-003",
                        "B2_ENDPOINT" => endpoint,
                        "B2_BUCKET" => "yomiri-books",
                        "B2_ACCESS_KEY_ID" => "key-id",
                        "B2_SECRET_ACCESS_KEY" => "test-secret",
                        _ => return None,
                    }
                    .to_owned(),
                )
            })
        };
        for endpoint in [
            "s3.eu-central-003.backblazeb2.com",
            "https://s3.eu-central-003.backblazeb2.com/",
        ] {
            let cfg = load(endpoint).unwrap().unwrap();
            assert_eq!(cfg.region, "eu-central-003");
            assert_eq!(cfg.bucket, "yomiri-books");
            assert!(!format!("{cfg:?}").contains("test-secret"));
        }
        for endpoint in [
            "https://s3.us-west-004.backblazeb2.com",
            "http://s3.eu-central-003.backblazeb2.com",
            "s3.eu-central-003.backblazeb2.com/other",
        ] {
            assert!(load(endpoint).is_err());
        }
        assert!(B2Config::load(|_| None).unwrap().is_none());
        assert!(
            B2Config::load(|key| (key == "B2_ACCESS_KEY_ID").then(|| "key-id".into())).is_err()
        );
    }

    #[test]
    fn cloudinary_url_takes_precedence_and_decodes_credentials() {
        let cfg = CloudinaryConfig::load(|key| {
            Some(
                match key {
                    "CLOUDINARY_URL" => "cloudinary://123:private%40value%3A%2F%2B@demo-cloud/",
                    "CLOUDINARY_UPLOAD_FOLDER" => "covers/custom",
                    _ => "legacy",
                }
                .to_owned(),
            )
        })
        .unwrap();
        assert_eq!(cfg.cloud_name.as_deref(), Some("demo-cloud"));
        assert_eq!(cfg.api_key.as_deref(), Some("123"));
        assert_eq!(
            cfg.api_secret.as_ref().unwrap().expose_secret(),
            "private@value:/+"
        );
        assert_eq!(cfg.upload_folder, "covers/custom");
        assert!(!format!("{cfg:?}").contains("private"));
    }

    #[test]
    fn cloudinary_supports_legacy_and_unconfigured_servers() {
        let cfg = CloudinaryConfig::load(|key| match key {
            "CLOUDINARY_CLOUD_NAME" => Some("demo".into()),
            "CLOUDINARY_API_KEY" => Some("456".into()),
            "CLOUDINARY_API_SECRET" => Some("legacy".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(cfg.cloud_name.as_deref(), Some("demo"));
        assert_eq!(cfg.api_key.as_deref(), Some("456"));
        assert_eq!(cfg.api_secret.unwrap().expose_secret(), "legacy");
        assert_eq!(cfg.upload_folder, DEFAULT_CLOUDINARY_FOLDER);
        let empty = CloudinaryConfig::load(|_| None).unwrap();
        assert!(
            empty.cloud_name.is_none() && empty.api_key.is_none() && empty.api_secret.is_none()
        );
    }

    #[test]
    fn invalid_cloudinary_url_never_leaks_or_uses_legacy_credentials() {
        for value in [
            "https://123:private@demo",
            "cloudinary://:private@demo",
            "cloudinary://123@demo",
            "cloudinary://123:private@",
            "cloudinary://123:private@demo/other",
            "cloudinary://123:private@demo:8080",
        ] {
            let err = CloudinaryConfig::load(|key| {
                Some(
                    if key == "CLOUDINARY_URL" {
                        value
                    } else {
                        "legacy"
                    }
                    .into(),
                )
            })
            .unwrap_err();
            let message = format!("{err:?}");
            assert!(message.contains("CLOUDINARY_URL"));
            assert!(!message.contains("private"));
        }
    }
}
