//! Two-tier hybrid cache (`MemoryL1Cache` + `UpstashL2Cache`) behind a unified `HybridCache`.

pub mod memory_l1;
pub mod upstash_l2;

use std::future::Future;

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

#[derive(Clone)]
pub struct HybridCache {
    l1: MemoryL1Cache,
    l2: UpstashL2Cache,
}

impl HybridCache {
    pub fn from_config(cfg: &UpstashConfig) -> AppResult<Self> {
        Ok(Self {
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
