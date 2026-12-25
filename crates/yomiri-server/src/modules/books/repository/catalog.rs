//! External HTTP catalog repository querying OpenLibrary & Google Books concurrently.

use std::{collections::HashSet, time::Duration};

use serde::Deserialize;

use crate::{
    domain::books::{MetadataCandidateDto, MetadataLookupInput},
    modules::books::ports::MetadataCatalogPort,
    pkg::{
        constants::EXTERNAL_HTTP_TIMEOUT_SECS,
        error::{AppError, AppResult},
    },
};

#[derive(Clone)]
pub struct ExternalCatalogRepository {
    http: reqwest::Client,
}

impl Default for ExternalCatalogRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalCatalogRepository {
    #[must_use]
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(EXTERNAL_HTTP_TIMEOUT_SECS.min(10)))
            .user_agent("yomiri-server/0.1 (book-metadata)")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http }
    }

    async fn query_openlibrary(
        &self,
        isbn: Option<&str>,
        title: Option<&str>,
        author: Option<&str>,
        limit: u8,
    ) -> Vec<MetadataCandidateDto> {
        let mut params: Vec<(&str, String)> = vec![
            ("limit", limit.to_string()),
            (
                "fields",
                "title,author_name,publisher,first_publish_year,isbn,language,subject,cover_i"
                    .to_string(),
            ),
        ];

        if let Some(code) = isbn.filter(|s| !s.is_empty()) {
            params.push(("isbn", code.to_string()));
        } else {
            if let Some(t) = title.filter(|s| !s.is_empty()) {
                params.push(("title", t.to_string()));
            }
            if let Some(a) = author.filter(|s| !s.is_empty()) {
                params.push(("author", a.to_string()));
            }
        }

        let Ok(resp) = self
            .http
            .get("https://openlibrary.org/search.json")
            .query(&params)
            .send()
            .await
        else {
            return Vec::new();
        };

        if !resp.status().is_success() {
            return Vec::new();
        }

        let Ok(parsed) = resp.json::<OpenLibraryResponse>().await else {
            return Vec::new();
        };
        parse_openlibrary_docs(parsed, isbn)
    }

    async fn query_google_books(
        &self,
        isbn: Option<&str>,
        title: Option<&str>,
        author: Option<&str>,
        limit: u8,
    ) -> Vec<MetadataCandidateDto> {
        let query_expr = if let Some(code) = isbn.filter(|s| !s.is_empty()) {
            format!("isbn:{code}")
        } else {
            let mut parts = Vec::new();
            if let Some(t) = title.filter(|s| !s.is_empty()) {
                parts.push(format!("intitle:{t}"));
            }
            if let Some(a) = author.filter(|s| !s.is_empty()) {
                parts.push(format!("inauthor:{a}"));
            }
            parts.join(" ")
        };

        if query_expr.trim().is_empty() {
            return Vec::new();
        }

        let Ok(resp) = self
            .http
            .get("https://www.googleapis.com/books/v1/volumes")
            .query(&[
                ("q", query_expr),
                ("maxResults", limit.to_string()),
                ("printType", "books".to_string()),
            ])
            .send()
            .await
        else {
            return Vec::new();
        };

        if !resp.status().is_success() {
            return Vec::new();
        }

        let Ok(parsed) = resp.json::<GoogleBooksResponse>().await else {
            return Vec::new();
        };
        parse_google_books_items(parsed)
    }
}

impl MetadataCatalogPort for ExternalCatalogRepository {
    async fn search_candidates(
        &self,
        query: &MetadataLookupInput,
    ) -> AppResult<Vec<MetadataCandidateDto>> {
        let isbn = query
            .isbn
            .as_deref()
            .map(clean_isbn)
            .filter(|s| !s.is_empty());
        let title = query
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let author = query
            .author
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let limit = query.limit.unwrap_or(8).clamp(1, 15);

        if isbn.is_none() && title.is_none() && author.is_none() {
            return Err(AppError::internal("Empty metadata lookup query"));
        }

        let (ol, gb) = tokio::join!(
            self.query_openlibrary(isbn.as_deref(), title.as_deref(), author.as_deref(), limit),
            self.query_google_books(isbn.as_deref(), title.as_deref(), author.as_deref(), limit)
        );

        Ok(merge_and_dedupe_candidates(gb, ol, limit as usize))
    }
}

#[derive(Debug, Deserialize)]
struct OpenLibraryResponse {
    #[serde(default)]
    docs: Vec<OpenLibraryDoc>,
}

#[derive(Debug, Deserialize)]
struct OpenLibraryDoc {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    author_name: Vec<String>,
    #[serde(default)]
    publisher: Vec<String>,
    #[serde(default)]
    first_publish_year: Option<i64>,
    #[serde(default)]
    isbn: Vec<String>,
    #[serde(default)]
    language: Vec<String>,
    #[serde(default)]
    subject: Vec<String>,
    #[serde(default)]
    cover_i: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct GoogleBooksResponse {
    #[serde(default)]
    items: Vec<GoogleVolumeItem>,
}

#[derive(Debug, Deserialize)]
struct GoogleVolumeItem {
    #[serde(rename = "volumeInfo")]
    volume_info: Option<GoogleVolumeInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleVolumeInfo {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    publisher: Option<String>,
    #[serde(default)]
    published_date: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    industry_identifiers: Vec<GoogleIdentifier>,
    #[serde(default)]
    image_links: Option<GoogleImageLinks>,
}

#[derive(Debug, Deserialize)]
struct GoogleIdentifier {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    identifier: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleImageLinks {
    extra_large: Option<String>,
    large: Option<String>,
    medium: Option<String>,
    thumbnail: Option<String>,
    small_thumbnail: Option<String>,
}

fn parse_openlibrary_docs(
    parsed: OpenLibraryResponse,
    preferred_isbn: Option<&str>,
) -> Vec<MetadataCandidateDto> {
    parsed
        .docs
        .into_iter()
        .filter_map(|doc| {
            let title = doc.title?.trim().to_string();
            if title.is_empty() {
                return None;
            }
            let author = doc.author_name.join(", ");
            let isbn = doc
                .isbn
                .iter()
                .find(|s| s.len() == 13)
                .or_else(|| doc.isbn.first())
                .cloned()
                .or_else(|| preferred_isbn.map(ToString::to_string));
            let cover_url = doc
                .cover_i
                .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"));

            Some(MetadataCandidateDto {
                source: "openlibrary".to_string(),
                title,
                author,
                description: None,
                publisher: doc.publisher.into_iter().next(),
                published_at: doc.first_publish_year.map(|y| y.to_string()),
                isbn,
                language: doc.language.into_iter().next(),
                subject: doc.subject.into_iter().next(),
                cover_url,
            })
        })
        .collect()
}

fn parse_google_books_items(parsed: GoogleBooksResponse) -> Vec<MetadataCandidateDto> {
    parsed
        .items
        .into_iter()
        .filter_map(|item| {
            let info = item.volume_info?;
            let title = info.title?.trim().to_string();
            if title.is_empty() {
                return None;
            }
            let author = info.authors.join(", ");
            let isbn = info
                .industry_identifiers
                .iter()
                .find(|id| id.kind == "ISBN_13")
                .or_else(|| {
                    info.industry_identifiers
                        .iter()
                        .find(|id| id.kind == "ISBN_10")
                })
                .map(|id| id.identifier.clone());
            let cover_url = info.image_links.and_then(|imgs| {
                imgs.extra_large
                    .or(imgs.large)
                    .or(imgs.medium)
                    .or(imgs.thumbnail)
                    .or(imgs.small_thumbnail)
                    .map(|u| u.replacen("http://", "https://", 1))
            });

            Some(MetadataCandidateDto {
                source: "google_books".to_string(),
                title,
                author,
                description: info.description,
                publisher: info.publisher,
                published_at: info.published_date,
                isbn,
                language: info.language,
                subject: info.categories.into_iter().next(),
                cover_url,
            })
        })
        .collect()
}

fn merge_and_dedupe_candidates(
    primary: Vec<MetadataCandidateDto>,
    secondary: Vec<MetadataCandidateDto>,
    limit: usize,
) -> Vec<MetadataCandidateDto> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cand in primary.into_iter().chain(secondary) {
        let key = format!(
            "{}::{}",
            cand.title.trim().to_ascii_lowercase(),
            cand.author.trim().to_ascii_lowercase()
        );
        if seen.insert(key) {
            out.push(cand);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

fn clean_isbn(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openlibrary_and_google_books_payloads() {
        let ol_json = r#"{
            "docs": [{
                "title": "Dune",
                "author_name": ["Frank Herbert"],
                "publisher": ["Chilton Books"],
                "first_publish_year": 1965,
                "isbn": ["0441172717", "9780441172719"],
                "language": ["eng"],
                "subject": ["Science Fiction"],
                "cover_i": 123456
            }]
        }"#;
        let ol: OpenLibraryResponse = serde_json::from_str(ol_json).expect("ol");
        let ol_cands = parse_openlibrary_docs(ol, None);
        assert_eq!(ol_cands.len(), 1);
        assert_eq!(ol_cands[0].isbn.as_deref(), Some("9780441172719"));
        assert_eq!(
            ol_cands[0].cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/123456-L.jpg")
        );

        let gb_json = r#"{
            "items": [{
                "volumeInfo": {
                    "title": "Dune",
                    "authors": ["Frank Herbert"],
                    "publisher": "Ace",
                    "publishedDate": "1990",
                    "description": "Desert planet Arrakis",
                    "industryIdentifiers": [{"type": "ISBN_13", "identifier": "9780441172719"}],
                    "imageLinks": {"thumbnail": "http://books.google.com/cover.jpg"}
                }
            }]
        }"#;
        let gb: GoogleBooksResponse = serde_json::from_str(gb_json).expect("gb");
        let gb_cands = parse_google_books_items(gb);
        assert_eq!(gb_cands.len(), 1);
        assert_eq!(
            gb_cands[0].cover_url.as_deref(),
            Some("https://books.google.com/cover.jpg")
        );

        let merged = merge_and_dedupe_candidates(gb_cands, ol_cands, 8);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].source, "google_books");
    }
}
