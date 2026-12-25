//! Pure book metadata lookup usecase with 7-day `CachePort` integration.

use crate::{
    domain::books::{MetadataCandidateDto, MetadataLookupInput, MetadataLookupResponseDto},
    modules::books::ports::MetadataCatalogPort,
    pkg::{
        cache::CachePort,
        constants::METADATA_CACHE_TTL_SECS,
        error::{AppError, AppResult, FieldViolation},
        security::otp::sha256_hex,
    },
};

pub async fn execute<C: CachePort, M: MetadataCatalogPort>(
    cache: &C,
    catalog: &M,
    input: MetadataLookupInput,
) -> AppResult<MetadataLookupResponseDto> {
    let isbn = input
        .isbn
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let author = input
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    if isbn.is_none() && title.is_none() && author.is_none() {
        return Err(AppError::validation(vec![FieldViolation::new(
            "title",
            "Masukkan minimal ISBN, judul, atau nama penulis buku",
        )]));
    }

    let limit = input.limit.unwrap_or(8).clamp(1, 15);
    let normalized = MetadataLookupInput {
        isbn: isbn.clone(),
        title: title.clone(),
        author: author.clone(),
        limit: Some(limit),
    };

    let raw_key = format!(
        "{}|{}|{}|{limit}",
        isbn.as_deref().unwrap_or("").to_ascii_lowercase(),
        title.as_deref().unwrap_or("").to_ascii_lowercase(),
        author.as_deref().unwrap_or("").to_ascii_lowercase(),
    );
    let cache_key = format!("meta:v1:{}", sha256_hex(&raw_key));

    if let Some(cached_json) = cache.get_str(&cache_key).await?
        && let Ok(candidates) = serde_json::from_str::<Vec<MetadataCandidateDto>>(&cached_json)
    {
        return Ok(build_response(candidates, true));
    }

    let candidates = catalog.search_candidates(&normalized).await?;
    if !candidates.is_empty()
        && let Ok(serialized) = serde_json::to_string(&candidates)
    {
        let _ = cache
            .set_str(&cache_key, &serialized, METADATA_CACHE_TTL_SECS)
            .await;
    }

    Ok(build_response(candidates, false))
}

fn build_response(
    candidates: Vec<MetadataCandidateDto>,
    cached: bool,
) -> MetadataLookupResponseDto {
    let first = candidates.first();
    MetadataLookupResponseDto {
        source: first
            .map(|c| c.source.clone())
            .unwrap_or_else(|| "none".to_string()),
        cached,
        title: first.map(|c| c.title.clone()),
        author: first.map(|c| c.author.clone()).filter(|a| !a.is_empty()),
        publisher: first.and_then(|c| c.publisher.clone()),
        description: first.and_then(|c| c.description.clone()),
        isbn: first.and_then(|c| c.isbn.clone()),
        cover_url: first.and_then(|c| c.cover_url.clone()),
        candidates,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use super::*;
    use crate::pkg::error::ErrorReason;

    #[derive(Clone, Default)]
    struct MockCache {
        map: Arc<Mutex<HashMap<String, String>>>,
    }

    impl CachePort for MockCache {
        async fn get_str(&self, key: &str) -> AppResult<Option<String>> {
            Ok(self.map.lock().expect("lock").get(key).cloned())
        }

        async fn set_str(&self, key: &str, value: &str, _ttl: u64) -> AppResult<()> {
            self.map
                .lock()
                .expect("lock")
                .insert(key.to_string(), value.to_string());
            Ok(())
        }

        async fn check_rate_limit(
            &self,
            _key: &str,
            limit: i64,
            _window: i64,
        ) -> AppResult<(bool, i64)> {
            Ok((true, limit))
        }
    }

    #[derive(Clone, Default)]
    struct CountingCatalog {
        calls: Arc<AtomicUsize>,
    }

    impl MetadataCatalogPort for CountingCatalog {
        async fn search_candidates(
            &self,
            _query: &MetadataLookupInput,
        ) -> AppResult<Vec<MetadataCandidateDto>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![MetadataCandidateDto {
                source: "openlibrary".to_string(),
                title: "Laut Bercerita".to_string(),
                author: "Leila S. Chudori".to_string(),
                description: Some("Novel sejarah Indonesia".to_string()),
                publisher: Some("Kepustakaan Populer Gramedia".to_string()),
                published_at: Some("2017".to_string()),
                isbn: Some("9786024246945".to_string()),
                language: Some("id".to_string()),
                subject: Some("Fiction".to_string()),
                cover_url: Some("https://covers.openlibrary.org/b/id/99-L.jpg".to_string()),
            }])
        }
    }

    #[tokio::test]
    async fn caches_metadata_results_for_subsequent_lookups() {
        let cache = MockCache::default();
        let catalog = CountingCatalog::default();
        let query = MetadataLookupInput {
            isbn: Some("9786024246945".to_string()),
            title: None,
            author: None,
            limit: Some(5),
        };

        let first = execute(&cache, &catalog, query.clone())
            .await
            .expect("first lookup");
        assert!(!first.cached);
        assert_eq!(first.title.as_deref(), Some("Laut Bercerita"));
        assert_eq!(catalog.calls.load(Ordering::SeqCst), 1);

        let second = execute(&cache, &catalog, query)
            .await
            .expect("second lookup cached");
        assert!(second.cached);
        assert_eq!(second.title.as_deref(), Some("Laut Bercerita"));
        assert_eq!(catalog.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn rejects_empty_query() {
        let err = execute(
            &MockCache::default(),
            &CountingCatalog::default(),
            MetadataLookupInput {
                isbn: Some("  ".to_string()),
                title: None,
                author: None,
                limit: None,
            },
        )
        .await
        .expect_err("must validate");
        assert_eq!(err.reason, ErrorReason::ValidationError);
    }
}
