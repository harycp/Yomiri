//! Local reading tools and optional user-initiated integrations.

pub mod anki;
pub mod app_lock;
pub mod koreader;
pub mod ocr;
pub mod opds;
pub mod speech;
pub mod updater;

use std::time::Duration;

use reqwest::Client;
use yomiri_models::{MetadataCandidate, YomiriError, YomiriResult};

const MAX_COVER_DOWNLOAD_BYTES: usize = 5 * 1024 * 1024;

/// Search public book indexes when requested by the reader.
pub async fn search_metadata_direct(
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let clean_isbn = isbn
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace(['-', ' '], ""));
    let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
    let clean_author = author.map(str::trim).filter(|s| !s.is_empty());

    if clean_isbn.is_none() && clean_title.is_none() && clean_author.is_none() {
        return Err(YomiriError::ValidationError(
            "Minimal satu kriteria (ISBN, judul, atau penulis) harus diisi".to_string(),
        ));
    }

    let max_results = limit.clamp(1, 20);
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("yomiri-desktop/0.1 (book-metadata-client)")
        .build()
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;

    let (ol_res, gb_res) = tokio::join!(
        fetch_openlibrary_direct(
            &client,
            clean_isbn.as_deref(),
            clean_title,
            clean_author,
            max_results
        ),
        fetch_google_books_direct(
            &client,
            clean_isbn.as_deref(),
            clean_title,
            clean_author,
            max_results
        )
    );

    let mut combined = Vec::new();
    match (ol_res, gb_res) {
        (Err(e1), Err(_)) => return Err(e1),
        (ol, gb) => {
            if let Ok(mut v) = ol {
                combined.append(&mut v);
            }
            if let Ok(mut v) = gb {
                combined.append(&mut v);
            }
        }
    }

    let mut deduped: Vec<MetadataCandidate> = Vec::new();
    for cand in combined {
        let key_title = cand.title.trim().to_ascii_lowercase();
        let key_author = cand.author.trim().to_ascii_lowercase();
        let duplicate = deduped.iter().any(|existing| {
            let same_isbn = existing
                .isbn
                .as_ref()
                .zip(cand.isbn.as_ref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            same_isbn
                || (existing.title.trim().eq_ignore_ascii_case(&key_title)
                    && existing.author.trim().eq_ignore_ascii_case(&key_author))
        });
        if !duplicate {
            deduped.push(cand);
        }
        if deduped.len() >= max_results {
            break;
        }
    }

    Ok(deduped)
}

async fn fetch_openlibrary_direct(
    client: &Client,
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let mut url = reqwest::Url::parse("https://openlibrary.org/search.json")
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    {
        let mut qp = url.query_pairs_mut();
        if let Some(i) = isbn {
            qp.append_pair("isbn", i);
        } else {
            if let Some(t) = title {
                qp.append_pair("title", t);
            }
            if let Some(a) = author {
                qp.append_pair("author", a);
            }
        }
        qp.append_pair("limit", &limit.to_string());
        qp.append_pair(
            "fields",
            "title,author_name,publisher,first_publish_year,isbn,language,subject,cover_i",
        );
    }

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "OpenLibrary HTTP {}",
            resp.status()
        )));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    let docs = json
        .get("docs")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for doc in docs {
        let Some(t) = doc.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let author_name = doc
            .get("author_name")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Penulis Tidak Diketahui".to_string());
        let publisher = doc
            .get("publisher")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let published_at = doc
            .get("first_publish_year")
            .and_then(serde_json::Value::as_i64)
            .map(|y| y.to_string());
        let found_isbn = doc
            .get("isbn")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .find(|s| s.len() == 13)
                    .or_else(|| arr.first().and_then(serde_json::Value::as_str))
            })
            .map(ToString::to_string);
        let language = doc
            .get("language")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let subject = doc
            .get("subject")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty());
        let cover_url = doc
            .get("cover_i")
            .and_then(serde_json::Value::as_i64)
            .map(|cid| format!("https://covers.openlibrary.org/b/id/{cid}-L.jpg"));

        out.push(MetadataCandidate {
            source: "openlibrary".to_string(),
            title: t.trim().to_string(),
            author: author_name,
            description: None,
            publisher,
            published_at,
            isbn: found_isbn,
            language,
            subject,
            cover_url,
        });
    }
    Ok(out)
}

async fn fetch_google_books_direct(
    client: &Client,
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
    limit: usize,
) -> YomiriResult<Vec<MetadataCandidate>> {
    let mut terms = Vec::new();
    if let Some(i) = isbn {
        terms.push(format!("isbn:{i}"));
    }
    if let Some(t) = title {
        terms.push(format!("intitle:{t}"));
    }
    if let Some(a) = author {
        terms.push(format!("inauthor:{a}"));
    }
    let query = terms.join("+");

    let mut url = reqwest::Url::parse("https://www.googleapis.com/books/v1/volumes")
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("q", &query);
        qp.append_pair("maxResults", &limit.to_string());
    }

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Google Books HTTP {}",
            resp.status()
        )));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
    let items = json
        .get("items")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in items {
        let Some(info) = item.get("volumeInfo") else {
            continue;
        };
        let Some(t) = info.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let author_name = info
            .get("authors")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Penulis Tidak Diketahui".to_string());
        let description = info
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let publisher = info
            .get("publisher")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let published_at = info
            .get("publishedDate")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let language = info
            .get("language")
            .and_then(serde_json::Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subject = info
            .get("categories")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(serde_json::Value::as_str)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty());
        let found_isbn = info
            .get("industryIdentifiers")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| {
                arr.iter()
                    .find(|x| x.get("type").and_then(serde_json::Value::as_str) == Some("ISBN_13"))
                    .or_else(|| arr.first())
                    .and_then(|x| x.get("identifier"))
                    .and_then(serde_json::Value::as_str)
            })
            .map(ToString::to_string);
        let cover_url = info
            .get("imageLinks")
            .and_then(|imgs| {
                imgs.get("large")
                    .or_else(|| imgs.get("medium"))
                    .or_else(|| imgs.get("thumbnail"))
                    .or_else(|| imgs.get("smallThumbnail"))
            })
            .and_then(serde_json::Value::as_str)
            .map(|raw| raw.replace("http://", "https://"));

        out.push(MetadataCandidate {
            source: "google_books".to_string(),
            title: t.trim().to_string(),
            author: author_name,
            description,
            publisher,
            published_at,
            isbn: found_isbn,
            language,
            subject,
            cover_url,
        });
    }
    Ok(out)
}

/// Downloads a remote cover URL with strict protocol, size ceiling (5 MiB), and magic-byte validation.
/// Returns `(extension, bytes)` on success.
pub async fn download_verified_cover_bytes(url: &str) -> YomiriResult<(String, Vec<u8>)> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(YomiriError::ValidationError(
            "URL sampul harus menggunakan http:// atau https://".to_string(),
        ));
    }

    let auth = opds::OpdsAuth {
        catalog_root_url: trimmed,
        username: "",
        password: None,
        allow_local_network: false,
    };
    let (mut resp, _) = opds::send_opds_get(trimmed, &auth, "image/*").await?;
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal mengunduh gambar sampul (HTTP {})",
            resp.status()
        )));
    }

    if let Some(len) = resp.content_length()
        && len as usize > MAX_COVER_DOWNLOAD_BYTES
    {
        return Err(YomiriError::ValidationError(
            "Ukuran gambar sampul melebihi batas 5 MiB".to_string(),
        ));
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| YomiriError::ServiceError("Gambar tidak dapat dimuat.".into()))?
    {
        if bytes.len() + chunk.len() > MAX_COVER_DOWNLOAD_BYTES {
            return Err(YomiriError::ValidationError(
                "Gambar melebihi 5 MiB.".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() || bytes.len() > MAX_COVER_DOWNLOAD_BYTES {
        return Err(YomiriError::ValidationError(
            "Data gambar sampul kosong atau terlalu besar".to_string(),
        ));
    }

    let ext = detect_image_magic_ext(&bytes).ok_or_else(|| {
        YomiriError::UnsupportedFormat(
            "Berkas yang diunduh bukan gambar PNG/JPEG/WebP/GIF yang valid".to_string(),
        )
    })?;

    Ok((ext.to_string(), bytes))
}

#[must_use]
pub fn detect_image_magic_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_valid_cover_magic_bytes_and_rejects_html() {
        assert_eq!(
            detect_image_magic_ext(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
            Some("png")
        );
        assert_eq!(
            detect_image_magic_ext(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("jpg")
        );
        assert_eq!(
            detect_image_magic_ext(b"RIFF\x12\x00\x00\x00WEBPvp8x"),
            Some("webp")
        );
        assert_eq!(detect_image_magic_ext(b"GIF89a..."), Some("gif"));
        assert_eq!(detect_image_magic_ext(b"<html>404</html>"), None);
    }
}

#[cfg(test)]
mod cover_policy_tests {
    #[tokio::test]
    async fn reject_cleartext_and_local_covers() {
        for url in [
            "http://example.org/test.jpg",
            "https://127.0.0.1/cover.jpg",
            "https://[::1]/cover.png",
        ] {
            assert!(matches!(
                super::download_verified_cover_bytes(url).await,
                Err(super::YomiriError::ValidationError(_) | super::YomiriError::Unauthorized(_))
            ));
        }
    }
}
