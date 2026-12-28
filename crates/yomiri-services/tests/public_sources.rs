//! Live checks require an explicit opt-in. CI validates the preset list without network access.
use yomiri_services::opds::{OpdsAuth, fetch_opds_feed, validate_opds_url};

fn sources() -> Vec<String> {
    let data: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../apps/ui/src/lib/catalogs.json")).unwrap();
    data.into_iter()
        .map(|o| o["url"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn public_presets_are_unique_https_urls() {
    let mut seen = std::collections::HashSet::new();
    for url in sources() {
        assert_eq!(validate_opds_url(&url, false).unwrap().scheme(), "https");
        assert!(seen.insert(url));
    }
    assert!(seen.len() >= 11);
}

#[tokio::test]
#[ignore = "queries external publishers"]
async fn live_catalogs() {
    let mut failures = vec![];
    for url in sources() {
        let auth = OpdsAuth {
            catalog_root_url: &url,
            username: "",
            password: None,
            allow_local_network: false,
        };
        match fetch_opds_feed(&url, &auth).await {
            Ok(feed) => {
                let usable = feed
                    .entries
                    .iter()
                    .filter(|e| e.navigation_href.is_some() || !e.acquisitions.is_empty())
                    .count();
                let direct = feed
                    .entries
                    .iter()
                    .filter(|e| {
                        e.acquisitions
                            .iter()
                            .any(|a| yomiri_services::opds::access(a, &url, false) == "download")
                    })
                    .count();
                let covers = feed
                    .entries
                    .iter()
                    .filter(|e| e.thumbnail_url.is_some())
                    .count();
                let lang = feed.entries.iter().find_map(|e| e.language.as_ref());
                println!(
                    "{url} {usable}/{} search={} next={} direct={direct} covers={covers} lang={lang:?}",
                    feed.entries.len(),
                    feed.search_url.is_some(),
                    feed.next_url.is_some()
                );
                if usable == 0 {
                    failures.push(url);
                }
            }
            Err(e) => {
                println!("{url} {e}");
                failures.push(url);
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "downloads public release to a discard sink without execution"]
async fn live_installer() {
    use yomiri_services::updater;
    let info = updater::check_github_updates("0.0.0", false).await.unwrap();
    for ext in ["exe", "msi"] {
        let result = updater::download(
            "0.0.0",
            &info.latest_version,
            ext,
            false,
            &mut std::io::sink(),
            None,
            |_| {},
        )
        .await
        .unwrap();
        assert!(result.size > 0);
        println!("Verified {ext} {} bytes", result.size);
    }
}

#[tokio::test]
#[ignore = "performs public catalog searches"]
async fn live_title_search() {
    for (url, query) in [
        ("https://id.wikisource.org/w/api.php", "Hikayat"),
        ("https://www.gutenberg.org/ebooks.opds/", "Austen"),
        ("https://manybooks.net/opds", "Austen"),
    ] {
        let auth = OpdsAuth {
            catalog_root_url: url,
            username: "",
            password: None,
            allow_local_network: false,
        };
        let root = fetch_opds_feed(url, &auth).await.unwrap();
        let results = yomiri_services::opds::search_opds_catalog(
            root.search_url.as_deref().unwrap(),
            query,
            &auth,
        )
        .await
        .unwrap();
        println!("{url} {} search results", results.entries.len());
        assert!(
            results
                .entries
                .iter()
                .any(|e| !e.acquisitions.is_empty() || e.navigation_href.is_some()),
            "{url}"
        );
    }
}
