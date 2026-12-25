//! L1 in-memory bounded cache backed by `moka::future::Cache`.

use std::time::Duration;

use moka::future::Cache;

#[derive(Clone)]
pub struct MemoryL1Cache {
    inner: Cache<String, String>,
}

impl MemoryL1Cache {
    #[must_use]
    pub fn new(max_capacity: u64, ttl_secs: u64) -> Self {
        let inner = Cache::builder()
            .max_capacity(max_capacity)
            .time_to_live(Duration::from_secs(ttl_secs))
            .build();
        Self { inner }
    }

    pub async fn get(&self, key: &str) -> Option<String> {
        self.inner.get(key).await
    }

    pub async fn set(&self, key: String, value: String) {
        self.inner.insert(key, value).await;
    }

    pub async fn delete(&self, key: &str) {
        self.inner.invalidate(key).await;
    }
}
