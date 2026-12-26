//! Two-tier hybrid cache (`MemoryL1Cache` + `UpstashL2Cache`) behind a unified `HybridCache`.

pub mod memory_l1;
pub mod upstash_l2;

use std::{future::Future, sync::Arc};
use tokio::sync::Mutex;

use crate::{config::UpstashConfig, pkg::error::AppResult};

pub use memory_l1::MemoryL1Cache;
pub use upstash_l2::UpstashL2Cache;

pub trait CachePort: Send + Sync + Clone + 'static {
    fn get_str(&self, key: &str) -> impl Future<Output = AppResult<Option<String>>> + Send;
    fn set_str(
        &self,
        key: &str,
        value: &str,
        ttl_secs: u64,
    ) -> impl Future<Output = AppResult<()>> + Send;
    fn check_rate_limit(
        &self,
        key: &str,
        limit: i64,
        window_secs: i64,
    ) -> impl Future<Output = AppResult<(bool, i64)>> + Send;
}

/// A successful compare-and-delete grants exactly one request the OTP.
pub trait OtpCachePort: CachePort {
    fn consume_otp(
        &self,
        key: &str,
        expected: &str,
    ) -> impl Future<Output = AppResult<bool>> + Send;
}

#[derive(Clone)]
pub struct HybridCache {
    local_otp_lock: Arc<Mutex<()>>,
    l1: MemoryL1Cache,
    l2: UpstashL2Cache,
}

impl HybridCache {
    pub fn from_config(cfg: &UpstashConfig) -> AppResult<Self> {
        Ok(Self {
            local_otp_lock: Arc::new(Mutex::new(())),
            l1: MemoryL1Cache::new(10_000, 600),
            l2: UpstashL2Cache::from_config(cfg)?,
        })
    }

    #[must_use]
    pub fn is_l2_configured(&self) -> bool {
        self.l2.is_configured()
    }
}

impl CachePort for HybridCache {
    async fn get_str(&self, key: &str) -> AppResult<Option<String>> {
        // One-time credentials must never be served from another replica's stale L1.
        if key.starts_with("otp:") && self.is_l2_configured() {
            return self.l2.get(key).await;
        }
        if let Some(hit) = self.l1.get(key).await {
            return Ok(Some(hit));
        }
        if let Some(hit) = self.l2.get(key).await? {
            self.l1.set(key.to_string(), hit.clone()).await;
            return Ok(Some(hit));
        }
        Ok(None)
    }

    async fn set_str(&self, key: &str, value: &str, ttl_secs: u64) -> AppResult<()> {
        if key.starts_with("otp:") {
            if self.is_l2_configured() {
                return self.l2.set(key, value, ttl_secs).await;
            }
            let _guard = self.local_otp_lock.lock().await;
            self.l1.set(key.to_string(), value.to_string()).await;
            return Ok(());
        }
        self.l1.set(key.to_string(), value.to_string()).await;
        self.l2.set(key, value, ttl_secs).await
    }

    async fn check_rate_limit(
        &self,
        key: &str,
        limit: i64,
        window_secs: i64,
    ) -> AppResult<(bool, i64)> {
        self.l2.incr_rate_limit(key, limit, window_secs).await
    }
}

impl OtpCachePort for HybridCache {
    async fn consume_otp(&self, key: &str, expected: &str) -> AppResult<bool> {
        if self.is_l2_configured() {
            return self.l2.compare_delete(key, expected).await;
        }
        let _guard = self.local_otp_lock.lock().await;
        if self.l1.get(key).await.as_deref() != Some(expected) {
            return Ok(false);
        }
        self.l1.delete(key).await;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_otp_claims_have_one_winner_and_preserve_replacements() {
        let cache = HybridCache::from_config(&UpstashConfig {
            rest_url: None,
            rest_token: None,
        })
        .unwrap();
        let key = "otp:test:user@example.invalid";
        cache.set_str(key, "old", 600).await.unwrap();
        cache.set_str(key, "new", 600).await.unwrap();
        assert!(!cache.consume_otp(key, "old").await.unwrap());
        let replica = cache.clone();
        let (a, b) = tokio::join!(
            cache.consume_otp(key, "new"),
            replica.consume_otp(key, "new")
        );
        assert_ne!(a.unwrap(), b.unwrap());
        assert!(cache.get_str(key).await.unwrap().is_none());
    }
}
