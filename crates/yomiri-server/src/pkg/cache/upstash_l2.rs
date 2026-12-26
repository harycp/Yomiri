//! L2 distributed cache & atomic rate limiter backed by Upstash Redis REST API.

use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};

use crate::{
    config::UpstashConfig,
    pkg::{
        constants::EXTERNAL_HTTP_TIMEOUT_SECS,
        error::{AppError, AppResult},
    },
};

#[derive(Clone)]
struct UpstashCredentials {
    rest_url: String,
    rest_token: SecretString,
}

#[derive(Clone)]
pub struct UpstashL2Cache {
    creds: Option<UpstashCredentials>,
    http: reqwest::Client,
}

impl UpstashL2Cache {
    pub fn from_config(cfg: &UpstashConfig) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(EXTERNAL_HTTP_TIMEOUT_SECS))
            .user_agent("yomiri-server/0.1")
            .build()
            .map_err(|err| {
                AppError::internal(format!("Failed to build Upstash HTTP client: {err}"))
            })?;

        let creds = match (&cfg.rest_url, &cfg.rest_token) {
            (Some(url), Some(tok)) => Some(UpstashCredentials {
                rest_url: url.clone(),
                rest_token: tok.clone(),
            }),
            _ => None,
        };

        Ok(Self { creds, http })
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.creds.is_some()
    }

    async fn command(&self, cmd: Value) -> AppResult<Value> {
        let Some(creds) = &self.creds else {
            return Ok(Value::Null);
        };

        let resp = self
            .http
            .post(&creds.rest_url)
            .bearer_auth(creds.rest_token.expose_secret())
            .json(&cmd)
            .send()
            .await
            .map_err(|err| AppError::internal(format!("Upstash REST request failed: {err}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            return Err(AppError::internal(format!(
                "Upstash REST returned {status}"
            )));
        }

        let payload: Value = resp
            .json()
            .await
            .map_err(|err| AppError::internal(format!("Upstash JSON decode failed: {err}")))?;
        if payload.get("error").is_some_and(|v| !v.is_null()) {
            return Err(AppError::internal("Upstash menolak perintah"));
        }
        payload
            .get("result")
            .cloned()
            .ok_or_else(|| AppError::internal("Respons Upstash tidak valid"))
    }

    pub async fn get(&self, key: &str) -> AppResult<Option<String>> {
        let res = self.command(json!(["GET", key])).await?;
        Ok(res.as_str().map(ToString::to_string))
    }

    pub async fn set(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()> {
        if !self.is_configured() {
            return Ok(());
        }
        let result = self
            .command(json!(["SET", key, value, "EX", ttl_secs]))
            .await?;
        if result.as_str() != Some("OK") {
            return Err(AppError::internal("Upstash gagal menyimpan data"));
        }
        Ok(())
    }

    pub(super) async fn compare_delete(&self, key: &str, expected: &str) -> AppResult<bool> {
        const CLAIM: &str = "if redis.call('GET', KEYS[1]) == ARGV[1] then return redis.call('DEL', KEYS[1]) end return 0";
        match self
            .command(json!(["EVAL", CLAIM, 1, key, expected]))
            .await?
            .as_i64()
        {
            Some(1) => Ok(true),
            Some(0) => Ok(false),
            _ => Err(AppError::internal("Respons konsumsi OTP tidak valid")),
        }
    }

    pub async fn incr_rate_limit(
        &self,
        key: &str,
        limit: i64,
        window_secs: i64,
    ) -> AppResult<(bool, i64)> {
        if !self.is_configured() {
            return Ok((true, limit));
        }
        const INCREMENT: &str = "local n = redis.call('INCR', KEYS[1]) if n == 1 or redis.call('TTL', KEYS[1]) < 0 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end return n";
        let count = self
            .command(json!(["EVAL", INCREMENT, 1, key, window_secs]))
            .await?
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or_else(|| AppError::internal("Penghitung Upstash tidak valid"))?;
        Ok((count <= limit, (limit - count).max(0)))
    }
}
