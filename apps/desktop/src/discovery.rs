//! Typed local discovery commands and short-lived catalog offers.
use crate::{AppState, ecosystem};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;
use tokio::sync::watch;
use yomiri_models::{OpdsEntry, OpdsFeed, OpdsLink, discovery::*};
use yomiri_services::opds;
use yomiri_storage::StorageEngine;

#[tauri::command]
pub async fn discover_library(
    state: State<'_, AppState>,
    input: Search,
) -> Result<Matches, String> {
    let s = state.storage.clone();
    tokio::task::spawn_blocking(move || s.discover(input))
        .await
        .map_err(|_| "Pencarian terhenti.")?
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn library_options(state: State<'_, AppState>) -> Result<LibraryOptions, String> {
    state.storage.discovery_options().map_err(|e| e.to_string())
}
#[tauri::command]
pub fn change_library(state: State<'_, AppState>, change: Change) -> Result<(), String> {
    state
        .storage
        .change_library(change)
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn choose_reading(
    state: State<'_, AppState>,
    intent: String,
    minutes: u32,
    skip: Vec<String>,
) -> Result<Vec<Pick>, String> {
    let s = state.storage.clone();
    tokio::task::spawn_blocking(move || s.picks(&intent, minutes, skip))
        .await
        .map_err(|_| "Pilihan belum tersedia.")?
        .map_err(|e| e.to_string())
}

pub const BRIN: &str = "brin-discovery";
const EXPIRED: &str = "Periksa kembali judul di sumber.";
#[derive(Clone)]
pub struct Offer {
    pub item: Saved,
    pub href: String,
    pub ext: String,
    pub source: String,
    pub root: String,
    pub bytes: Option<u64>,
    created: Instant,
}
#[derive(Default)]
pub struct CatalogSession {
    offers: Mutex<VecDeque<(String, Offer)>>,
    running: Mutex<Option<(String, watch::Sender<bool>)>>,
}
impl CatalogSession {
    pub fn clear(&self) {
        if let Ok(mut m) = self.offers.lock() {
            m.clear();
        }
        if let Ok(mut r) = self.running.lock()
            && let Some((_, tx)) = r.take()
        {
            let _ = tx.send(true);
        }
    }
    fn resolve(&self, token: &str) -> Result<Offer, String> {
        self.offers
            .lock()
            .map_err(|_| EXPIRED)?
            .iter()
            .rev()
            .find(|(key, offer)| {
                token == key && offer.created.elapsed() < Duration::from_secs(1800)
            })
            .map(|(_, o)| o.clone())
            .ok_or_else(|| EXPIRED.to_string())
    }
    pub async fn transfer(
        &self,
        store: &StorageEngine,
        token: String,
        progress: tauri::ipc::Channel<(u64, Option<u64>)>,
    ) -> Result<(yomiri_models::Book, bool), String> {
        let offer = self.resolve(&token)?;
        if offer.ext.is_empty() {
            return Err(EXPIRED.into());
        }
        let (tx, mut rx) = watch::channel(false);
        {
            let mut r = self.running.lock().map_err(|_| EXPIRED)?;
            if r.as_ref().is_some_and(|(_, t)| !t.is_closed()) {
                return Err("Unduhan masih berjalan.".into());
            }
            *r = Some((token, tx));
        }
        let out = tokio::select! {
        biased;
        _=rx.changed()=>return Err("Unduhan dibatalkan.".into()),
        result=ecosystem::download_and_import_opds_book(store,&offer,|bytes,total|{let _=progress.send((bytes,total));})=>result.map_err(|e|e.to_string())?
        };
        store
            .link_origin(&offer.item.key, &out.0.id)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    pub fn prepare(
        &self,
        store: &StorageEngine,
        source: &str,
        mut feed: OpdsFeed,
    ) -> Result<OpdsFeed, String> {
        let cat = ecosystem::find_catalog(store, source).map_err(|e| e.to_string())?;
        let library = store.list_books(false).map_err(|e| e.to_string())?;
        let mut lookup: HashMap<String, Vec<usize>> = HashMap::new();
        let origins = store.origins().map_err(|e| e.to_string())?;
        let by_id: HashMap<_, _> = library
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        for (k, b) in origins {
            if let Some(i) = by_id.get(b.as_str()) {
                lookup.entry(k).or_default().push(*i);
            }
        }
        for (i, b) in library.iter().enumerate() {
            for key in [
                b.isbn.as_deref().and_then(edition),
                b.identifier.as_deref().and_then(edition),
                b.identifier.as_deref().and_then(work),
                similar(&b.title, &b.author),
            ]
            .into_iter()
            .flatten()
            {
                lookup.entry(key).or_default().push(i);
            }
        }
        let mut grants = self.offers.lock().map_err(|_| EXPIRED)?;
        for e in feed.entries.iter_mut().filter(|e| !e.is_navigation) {
            let author = e.authors.join(", ");
            let key = format!(
                "{:x}",
                Sha256::digest(format!(
                    "{source}\0{}\0{}\0{author}\0{:?}\0{:?}\0{:?}\0{:?}",
                    e.id,
                    e.title,
                    e.language,
                    e.published,
                    e.discovery.identifier,
                    e.discovery.translator
                ))
            );
            let info = &mut e.discovery;
            info.key = key.clone();
            let identifier = info.identifier.as_deref().unwrap_or(&e.id);
            info.group = work(&e.id)
                .or_else(|| {
                    edition(identifier).map(|v| {
                        format!(
                            "{v}|{}|{}|{}",
                            e.title.to_lowercase(),
                            author.to_lowercase(),
                            e.language.as_deref().unwrap_or_default()
                        )
                    })
                })
                .unwrap_or_else(|| key.clone());
            let mut visited = HashSet::new();
            for id in [
                Some(key.clone()),
                edition(identifier),
                work(&e.id),
                similar(&e.title, &author),
            ]
            .into_iter()
            .flatten()
            {
                if let Some(list) = lookup.get(&id) {
                    for i in list.iter().take(16) {
                        let b = &library[*i];
                        if !visited.insert(*i) || !store.available_book(b.local_path.as_deref()) {
                            continue;
                        }
                        let conflict = e
                            .language
                            .as_ref()
                            .zip(b.language.as_ref())
                            .is_some_and(|(a, b)| !a.eq_ignore_ascii_case(b))
                            || !e.title.eq_ignore_ascii_case(&b.title);
                        if id == key
                            || (!conflict
                                && id.starts_with("isbn:")
                                && !author.is_empty()
                                && author.eq_ignore_ascii_case(&b.author))
                        {
                            info.local.push(b.id.clone())
                        } else {
                            info.possible.push(b.id.clone())
                        }
                    }
                }
            }
            let mut formats = Vec::new();
            let mut seen = HashSet::new();
            e.acquisitions
                .retain(|a| seen.insert((a.href.clone(), a.rel.clone(), a.format_ext.clone())));
            for a in &mut e.acquisitions {
                a.access = opds::access(a, &cat.url, cat.allow_local_network).into();
                if (a.access == "download" || a.access == "page")
                    && let Some(ext) = &a.format_ext
                {
                    formats.push(ext.clone());
                }
            }
            let item = Saved {
                key,
                title: clean(&e.title),
                author: clean(&author),
                source: source.to_string(),
                language: clean(e.language.as_deref().unwrap_or_default()),
                published: clean(e.published.as_deref().unwrap_or_default()),
                formats,
                wanted: false,
                pending: None,
                checked: chrono::Utc::now().to_rfc3339(),
            };
            let base = Offer {
                item,
                href: String::new(),
                ext: String::new(),
                source: source.to_string(),
                root: cat.url.clone(),
                bytes: None,
                created: Instant::now(),
            };
            let mut grant = |o| {
                let token = uuid::Uuid::new_v4().to_string();
                grants.push_back((token.clone(), o));
                if grants.len() > 16384 {
                    grants.pop_front();
                }
                token
            };
            info.token = grant(base.clone());
            for a in &mut e.acquisitions {
                if matches!(a.access.as_str(), "download" | "page") {
                    a.token = grant(Offer {
                        href: a.href.clone(),
                        ext: a.format_ext.clone().unwrap_or_default(),
                        bytes: a.bytes,
                        ..base.clone()
                    });
                }
                a.href.clear();
            }
        }
        Ok(feed)
    }
}
fn similar(title: &str, author: &str) -> Option<String> {
    (!author.trim().is_empty()).then(|| {
        format!(
            "similar:{}|{}",
            title.trim().to_lowercase(),
            author.trim().to_lowercase()
        )
    })
}
fn clean(s: &str) -> String {
    s.split_whitespace()
        .filter(|w| {
            !w.contains("://") && !w.contains('\\') && !w.starts_with('/') && !w.contains('?')
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect()
}
#[tauri::command]
pub fn cancel_catalog_transfer(session: State<'_, CatalogSession>, token: String) {
    if let Ok(r) = session.running.lock()
        && let Some((key, tx)) = r.as_ref()
        && key == &token
    {
        let _ = tx.send(true);
    }
}
#[tauri::command]
pub fn clear_catalog_session(session: State<'_, CatalogSession>) {
    session.clear();
}
#[tauri::command]
pub fn save_catalog_reference(
    state: State<'_, AppState>,
    session: State<'_, CatalogSession>,
    key: String,
    token: Option<String>,
    wanted: bool,
    pending: Option<String>,
) -> Result<(), String> {
    let mut value = if let Some(t) = token {
        let offer = session.resolve(&t)?;
        if offer.item.key != key {
            return Err(EXPIRED.into());
        }
        offer.item
    } else {
        state
            .storage
            .discovery_options()
            .map_err(|e| e.to_string())?
            .saved
            .into_iter()
            .find(|s| s.key == key)
            .ok_or(EXPIRED)?
    };
    if pending.as_ref().is_some_and(|p| !value.formats.contains(p)) {
        return Err(EXPIRED.into());
    }
    value.wanted = wanted;
    value.pending = pending;
    state
        .storage
        .save_reference(&value)
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct Title {
    id: u32,
    path: String,
    title: String,
    author: String,
    year: u32,
    doi: String,
}
fn curated() -> Result<OpdsFeed, String> {
    let books: Vec<Title> = serde_json::from_str(include_str!("brin.json")).map_err(|_| EXPIRED)?;
    let base = "https://penerbit.brin.go.id/press/catalog";
    let entries = books
        .into_iter()
        .map(|b| {
            let page = format!("{base}/book/{}", b.id);
            OpdsEntry {
                id: if b.doi.is_empty() {
                    page.clone()
                } else {
                    b.doi
                },
                title: b.title,
                authors: vec![b.author],
                language: Some("id".into()),
                publisher: Some("Penerbit BRIN".into()),
                published: Some(b.year.to_string()),
                discovery: yomiri_models::CatalogDetails {
                    page: Some(page),
                    ..Default::default()
                },
                acquisitions: vec![OpdsLink {
                    href: format!("{base}/download/{}/{}", b.id, b.path),
                    rel: "http://opds-spec.org/acquisition/open-access".into(),
                    mime_type: "application/pdf".into(),
                    format_ext: Some("pdf".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }
        })
        .collect();
    Ok(OpdsFeed {
        entries,
        title: "Penerbit BRIN".into(),
        url: base.into(),
        search_url: None,
        next_url: None,
        prev_url: None,
    })
}
#[tauri::command]
pub fn curated_catalog(
    state: State<'_, AppState>,
    session: State<'_, CatalogSession>,
) -> Result<OpdsFeed, String> {
    session.prepare(&state.storage, BRIN, curated()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offers_require_a_fresh_session() {
        let dir = tempfile::tempdir().unwrap();
        let s = StorageEngine::open_in_vault(dir.path()).unwrap();
        let session = CatalogSession::default();
        let feed = session.prepare(&s, BRIN, curated().unwrap()).unwrap();
        assert_eq!(feed.entries.len(), 6);
        let link = &feed.entries[0].acquisitions[0];
        assert_eq!(link.access, "download");
        assert!(link.href.is_empty());
        assert!(session.resolve("https://example.com/book.pdf").is_err());
        assert!(session.resolve(&link.token).is_ok());
        session.clear();
        assert!(session.resolve(&link.token).is_err());
    }
    #[tokio::test]
    #[ignore = "manual live publisher import, uses a disposable library"]
    async fn publisher_import() {
        let dir = tempfile::tempdir().unwrap();
        let s = StorageEngine::open_in_vault(dir.path()).unwrap();
        let session = CatalogSession::default();
        let feed = session.prepare(&s, BRIN, curated().unwrap()).unwrap();
        let mut passed = 0;
        for e in feed.entries {
            let link = &e.acquisitions[0];
            let offer = session.resolve(&link.token).unwrap();
            match ecosystem::download_and_import_opds_book(&s, &offer, |_, _| {}).await {
                Ok((book, false)) => {
                    let p = crate::session::resolve_book_vault_path(&s, &book.id).unwrap();
                    assert!(yomiri_formats::open_book(&p, None).is_ok());
                    passed += 1;
                    println!("{} {}", book.title, book.file_size);
                }
                Ok(_) => panic!("unexpected duplicate"),
                Err(e) => println!("{} {e}", offer.item.title),
            }
        }
        assert_eq!(passed, 6);
    }
}
