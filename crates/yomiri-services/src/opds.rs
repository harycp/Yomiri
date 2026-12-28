//! Hardened OPDS 1.2 (Atom XML) & OPDS 2.0 (JSON) Catalog Client.
//!
//! Security & spec guarantees:
//! - Parses both OPDS 1.2 Atom XML (`quick-xml`, namespace-aware `<atom:feed>`, `xml:base`,
//!   multi-`rel`, MIME parameter stripping, OpenSearch `{param?}` stripping) and OPDS 2.0 JSON.
//! - Cross-origin credential isolation: Basic Auth is attached ONLY when `(scheme, host, port)`
//!   matches the catalog root origin and never across HTTPS -> HTTP downgrades.
//! - Cross-boundary SSRF protection: strictly `http://`/`https://`; unconditionally blocks
//!   link-local/cloud-metadata (`169.254.0.0/16`, `fe80::/10`, `0.0.0.0/8`); blocks public
//!   catalogs from redirecting or linking into private/loopback LAN hosts while allowing
//!   explicitly local self-hosted Calibre/Komga/Kavita catalogs.
//! - Hard size caps: 10 MiB for feeds, 500 MiB streaming download directly to disk.

use std::{fs::File, io::Write, net::IpAddr, path::Path, time::Duration};

use reqwest::{Client, Url, redirect::Policy};
use yomiri_models::{OpdsEntry, OpdsFeed, OpdsLink, YomiriError, YomiriResult};
use yomiri_xml::{Reader, events::Event};

const MAX_FEED_BYTES: usize = 10 * 1024 * 1024;
const MAX_BOOK_DOWNLOAD_BYTES: u64 = 500 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct OpdsAuth<'a> {
    pub catalog_root_url: &'a str,
    pub username: &'a str,
    pub password: Option<&'a str>,
    pub allow_local_network: bool,
}

fn origin_tuple(url: &Url) -> (String, String, u16) {
    (
        url.scheme().to_ascii_lowercase(),
        url.host_str().unwrap_or("").to_ascii_lowercase(),
        url.port_or_known_default().unwrap_or(0),
    )
}

fn is_always_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast() || v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
        }
    }
}

/// Validates URL scheme (`http`/`https`) and guards against SSRF into metadata or cross-boundary LAN.
pub fn validate_opds_url(raw: &str, allow_local_network: bool) -> YomiriResult<Url> {
    let url = Url::parse(raw.trim())
        .map_err(|_| YomiriError::ValidationError("Alamat katalog tidak valid.".to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(YomiriError::ValidationError(
            "Alamat katalog harus memakai http:// atau https://.".to_string(),
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| YomiriError::ValidationError("Host katalog tidak ditemukan.".to_string()))?;

    if !url.username().is_empty() || url.password().is_some() {
        return Err(YomiriError::ValidationError(
            "Gunakan kolom akun untuk kredensial katalog.".into(),
        ));
    }
    let host = host.trim_start_matches('[').trim_end_matches(']');
    // Check literal IP or resolved addresses
    if let Ok(ip) = host.parse::<IpAddr>() {
        let ip = ip.to_canonical();
        if is_always_blocked_ip(ip) {
            return Err(YomiriError::Unauthorized(
                "Alamat tujuan diblokir demi keamanan jaringan.".to_string(),
            ));
        }
        if !allow_local_network && is_private_or_loopback_ip(ip) {
            return Err(YomiriError::Unauthorized(
                "Katalog publik tidak diizinkan mengakses jaringan lokal.".to_string(),
            ));
        }
    } else {
        let lower = host.trim_end_matches('.').to_ascii_lowercase();
        if !allow_local_network
            && (lower == "localhost" || lower.ends_with(".local") || lower.ends_with(".localhost"))
        {
            return Err(YomiriError::Unauthorized(
                "Katalog publik tidak diizinkan mengakses jaringan lokal.".to_string(),
            ));
        }
    }

    Ok(url)
}

fn should_attach_auth(target: &Url, auth: &OpdsAuth<'_>) -> bool {
    if auth.username.trim().is_empty() && auth.password.is_none() {
        return false;
    }
    let Ok(root) = Url::parse(auth.catalog_root_url.trim()) else {
        return false;
    };
    // Never downgrade HTTPS credentials to HTTP or leak across different origins
    if root.scheme().eq_ignore_ascii_case("https") && !target.scheme().eq_ignore_ascii_case("https")
    {
        return false;
    }
    origin_tuple(&root) == origin_tuple(target)
}

fn opds_builder() -> reqwest::ClientBuilder {
    // Handle redirects manually so we validate every hop for SSRF and strip auth cross-origin
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .redirect(Policy::none())
        .user_agent(concat!(
            "Yomiri/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/harycp/Yomiri)"
        ))
}

pub(crate) async fn send_opds_get(
    initial_url: &str,
    auth: &OpdsAuth<'_>,
    accept: &str,
) -> YomiriResult<(reqwest::Response, Url)> {
    let allow_local = auth.allow_local_network;
    let mut current = validate_opds_url(initial_url, allow_local)?;

    for _hop in 0..6 {
        let mut builder = opds_builder();
        if let Some(host) = current.domain() {
            let port = current.port_or_known_default().unwrap_or(443);
            let ips = tokio::net::lookup_host((host, port)).await.map_err(|_| {
                YomiriError::ServiceError("Alamat katalog tidak dapat dijangkau.".into())
            })?;
            let ips: Vec<_> = ips.collect();
            if ips.is_empty() {
                return Err(YomiriError::ServiceError(
                    "Alamat katalog tidak ditemukan.".into(),
                ));
            }
            for address in &ips {
                let ip = address.ip().to_canonical();
                if is_always_blocked_ip(ip) || (!allow_local && is_private_or_loopback_ip(ip)) {
                    return Err(YomiriError::Unauthorized(
                        "Tujuan jaringan tidak diizinkan.".into(),
                    ));
                }
            }
            builder = builder.resolve_to_addrs(host, &ips);
        }
        let client = builder
            .build()
            .map_err(|_| YomiriError::ServiceError("Koneksi katalog tidak tersedia.".into()))?;
        let mut req = client.get(current.clone()).header("Accept", accept);
        if accept == "*/*" {
            req = req.timeout(Duration::from_secs(600));
        }
        if should_attach_auth(&current, auth) {
            req = req.basic_auth(auth.username.trim(), auth.password);
        }
        let resp = req.send().await.map_err(|e| {
            YomiriError::ServiceError(format!("Gagal memuat katalog: {}", e.without_url()))
        })?;

        if resp.status().is_redirection()
            && let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok())
        {
            let next = current
                .join(loc.trim())
                .map_err(|e| YomiriError::ServiceError(e.to_string()))?;
            if current.scheme() == "https" && next.scheme() == "http" {
                return Err(YomiriError::Unauthorized(
                    "Pengalihan ke koneksi tidak aman ditolak.".into(),
                ));
            }
            current = validate_opds_url(next.as_str(), allow_local)?;
            continue;
        }
        return Ok((resp, current));
    }

    Err(YomiriError::ServiceError(
        "Terlalu banyak pengalihan alamat pada katalog.".to_string(),
    ))
}

fn valid_page(raw: &str) -> bool {
    validate_opds_url(raw, false).is_ok_and(|url| url.scheme() == "https" && url.query().is_none())
}
/// Acquisition is a source declaration. A filename or MIME type alone grants no access.
pub fn access(link: &OpdsLink, root: &str, local: bool) -> &'static str {
    let Ok(url) = validate_opds_url(&link.href, local) else {
        return "unknown";
    };
    let Ok(base) = validate_opds_url(root, local) else {
        return "unknown";
    };
    let rel = link.rel.trim();
    if rel.ends_with("/borrow") {
        return "borrow";
    }
    if rel.ends_with("/sample") || rel.ends_with("/preview") {
        return "sample";
    }
    if !matches!(
        rel,
        "http://opds-spec.org/acquisition" | "http://opds-spec.org/acquisition/open-access"
    ) || link
        .format_ext
        .as_deref()
        .and_then(yomiri_models::BookFormat::from_extension)
        .is_none()
        || (url.scheme() != "https" && !local)
    {
        return "unknown";
    }
    if root == WIKISUMBER {
        return if url.host_str() == Some("ws-export.wmcloud.org") {
            "page"
        } else {
            "unknown"
        };
    }
    if rel.ends_with("/open-access")
        || (origin_tuple(&url) == origin_tuple(&base)
            && !matches!(base.host_str(), Some("manybooks.net" | "unglue.it")))
    {
        return "download";
    }
    "unknown"
}
const WIKISUMBER: &str = "https://id.wikisource.org/w/api.php";
const GUTENBERG: &str = "https://www.gutenberg.org/ebooks.opds/";

async fn bounded_text(mut response: reqwest::Response, limit: usize) -> YomiriResult<String> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| YomiriError::ServiceError("Koneksi katalog terputus.".into()))?
    {
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(YomiriError::ParseError(
                "Ukuran daftar katalog melebihi batas aman.".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Convert Indonesian Wikisource main-namespace search results to the shared reader model.
fn wikisumber_feed(text: &str, query: &str) -> YomiriResult<OpdsFeed> {
    #[derive(serde::Deserialize)]
    struct Response {
        query: Results,
    }
    #[derive(serde::Deserialize)]
    struct Results {
        search: Vec<Page>,
    }
    #[derive(serde::Deserialize)]
    struct Page {
        title: String,
        pageid: u64,
    }
    let data: Response = serde_json::from_str(text)
        .map_err(|_| YomiriError::ParseError("Hasil Wikisumber tidak tersedia.".into()))?;
    let mut entries = Vec::new();
    for page in data.query.search {
        let mut link = Url::parse("https://ws-export.wmcloud.org/").expect("static URL");
        link.query_pairs_mut()
            .append_pair("lang", "id")
            .append_pair("page", &page.title.replace(' ', "_"))
            .append_pair("format", "epub");
        entries.push(OpdsEntry {
            discovery: Default::default(),
            id: format!("wikisumber-{}", page.pageid),
            title: page.title,
            authors: vec![],
            language: Some("id".into()),
            publisher: None,
            published: None,
            updated: None,
            summary: None,
            cover_url: None,
            thumbnail_url: None,
            is_navigation: false,
            navigation_href: None,
            acquisitions: vec![OpdsLink {
                access: String::new(),
                token: String::new(),
                bytes: None,
                href: link.into(),
                rel: "http://opds-spec.org/acquisition".into(),
                mime_type: "application/epub+zip".into(),
                title: None,
                format_ext: Some("epub".into()),
            }],
        });
    }
    Ok(OpdsFeed {
        title: format!("Wikisumber Indonesia · {query}"),
        url: WIKISUMBER.into(),
        search_url: Some(WIKISUMBER.into()),
        next_url: None,
        prev_url: None,
        entries,
    })
}

async fn wikisumber_search(query: &str, auth: &OpdsAuth<'_>) -> YomiriResult<OpdsFeed> {
    let mut url = Url::parse(WIKISUMBER).expect("static URL");
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("list", "search"),
        ("srsearch", &format!("intitle:{query}")),
        ("srnamespace", "0"),
        ("srlimit", "30"),
        ("srprop", ""),
        ("format", "json"),
    ]);
    let (response, _) = send_opds_get(url.as_str(), auth, "application/json").await?;
    if !response.status().is_success() {
        return Err(YomiriError::ServiceError(
            "Wikisumber tidak tersedia.".into(),
        ));
    }
    wikisumber_feed(&bounded_text(response, MAX_FEED_BYTES).await?, query)
}

/// Fetches and parses an OPDS 1.2 (Atom XML) or OPDS 2.0 (JSON) feed page.
pub async fn fetch_opds_feed(feed_url: &str, auth: &OpdsAuth<'_>) -> YomiriResult<OpdsFeed> {
    if feed_url == WIKISUMBER && auth.catalog_root_url == WIKISUMBER {
        return wikisumber_search("Hikayat", auth).await;
    }
    let accept =
        "application/opds+json, application/atom+xml, application/xml, text/xml;q=0.9, */*;q=0.5";
    let (resp, final_url) = send_opds_get(feed_url, auth, accept).await?;

    if resp.status().as_u16() == 401 {
        return Err(YomiriError::Unauthorized(
            "Katalog ini memerlukan nama pengguna dan kata sandi.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Katalog tidak dapat dimuat (kode {}).",
            resp.status().as_u16()
        )));
    }

    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let text = bounded_text(resp, MAX_FEED_BYTES).await?;
    let trimmed = text.trim_start();
    if content_type.contains("json") || trimmed.starts_with('{') {
        parse_opds2_json(&text, &final_url)
    } else {
        parse_opds1_atom(&text, &final_url)
    }
}

/// Resolves an OPDS search link (either direct template or OpenSearch Description XML) and executes the query.
pub async fn search_opds_catalog(
    search_link: &str,
    query: &str,
    auth: &OpdsAuth<'_>,
) -> YomiriResult<OpdsFeed> {
    let clean_query = query.trim();
    if clean_query.is_empty() {
        return Err(YomiriError::ValidationError(
            "Masukkan kata kunci pencarian.".to_string(),
        ));
    }
    if clean_query.chars().count() > 200 {
        return Err(YomiriError::ValidationError(
            "Batasi pencarian hingga 200 karakter.".into(),
        ));
    }
    if auth.catalog_root_url == WIKISUMBER && search_link == WIKISUMBER {
        return wikisumber_search(clean_query, auth).await;
    }
    let encoded_query = percent_encode_query(clean_query);
    if auth.catalog_root_url == GUTENBERG {
        return fetch_opds_feed(
            &format!("https://www.gutenberg.org/ebooks/search.opds/?query={encoded_query}"),
            auth,
        )
        .await;
    }

    let target_url = if search_link.contains("{searchTerms}")
        || search_link.contains("%7BsearchTerms%7D")
        || search_link.contains("{?query}")
    {
        substitute_search_template(search_link, &encoded_query)
    } else {
        // Fetch OpenSearch Description Document and resolve <Url template="..."> against search_link
        let (resp, osd_final_url) = send_opds_get(
            search_link,
            auth,
            "application/opensearchdescription+xml, application/xml, text/xml, */*",
        )
        .await?;
        if !resp.status().is_success() {
            return Err(YomiriError::ServiceError(format!(
                "Layanan pencarian katalog tidak tersedia (kode {}).",
                resp.status().as_u16()
            )));
        }
        let xml = bounded_text(resp, 256 * 1024).await?;
        let template = extract_opensearch_template(&xml).ok_or_else(|| {
            YomiriError::ParseError("Format pencarian katalog tidak dikenali.".to_string())
        })?;
        let resolved_tpl = osd_final_url
            .join(&template)
            .map(|u| u.to_string())
            .unwrap_or(template);
        substitute_search_template(&resolved_tpl, &encoded_query)
    };

    fetch_opds_feed(&target_url, auth).await
}

/// Streams a book acquisition URL directly to `dest_path` with a strict 500 MiB size cap.
pub async fn download_opds_book_to_path(
    acquisition_url: &str,
    auth: &OpdsAuth<'_>,
    dest_path: &Path,
    budget: Option<u64>,
    progress: impl Fn(u64, Option<u64>),
) -> YomiriResult<u64> {
    let (mut resp, _) = send_opds_get(acquisition_url, auth, "*/*").await?;
    if resp.status().as_u16() == 401 {
        return Err(YomiriError::Unauthorized(
            "Unduhan memerlukan autentikasi katalog.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(YomiriError::ServiceError(format!(
            "Gagal mengunduh buku (kode {}).",
            resp.status().as_u16()
        )));
    }

    let total = resp.content_length();
    if total.is_some_and(|n| n > MAX_BOOK_DOWNLOAD_BYTES) {
        return Err(YomiriError::ValidationError(
            "Ukuran buku melampaui 500 MB.".into(),
        ));
    }
    if resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|mime| mime.starts_with("text/html"))
    {
        return Err(YomiriError::ServiceError(
            "Penyedia mengembalikan halaman web. Judul ini mungkin memerlukan akun.".into(),
        ));
    }
    if budget.zip(total).is_some_and(|(max, size)| size > max) {
        return Err(YomiriError::StorageError(
            "Ruang tidak cukup untuk mengunduh buku.".into(),
        ));
    }
    let mut file = File::create_new(dest_path)?;
    let mut notified = 0u64;
    progress(0, total);
    let mut written = 0u64;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| YomiriError::ServiceError(e.to_string()))?
    {
        written = written.saturating_add(chunk.len() as u64);
        if budget.is_some_and(|max| written > max) {
            return Err(YomiriError::StorageError(
                "Ruang tidak cukup untuk mengunduh buku.".into(),
            ));
        }
        if written > MAX_BOOK_DOWNLOAD_BYTES {
            drop(file);
            let _ = std::fs::remove_file(dest_path);
            return Err(YomiriError::ValidationError(
                "Ukuran berkas buku melebihi batas maksimal 500 MB.".to_string(),
            ));
        }
        file.write_all(&chunk)?;
        if written - notified >= total.unwrap_or(25 * 1024 * 1024).div_ceil(100).max(16384) {
            progress(written, total);
            notified = written;
        }
    }
    if written == 0 || total.is_some_and(|size| written != size) {
        return Err(YomiriError::ServiceError(
            "Unduhan buku tidak lengkap.".into(),
        ));
    }
    file.flush()?;
    progress(written, total);
    Ok(written)
}

// ============================================================================
// OPDS 1.2 Atom XML Parser (`quick-xml`, namespace-aware)
// ============================================================================

#[derive(Default)]
struct RawAtomEntry {
    identifier: Option<String>,
    rights: Option<String>,
    id: String,
    title: String,
    authors: Vec<String>,
    summary: String,
    content: String,
    publisher: Option<String>,
    language: Option<String>,
    published: Option<String>,
    updated: Option<String>,
    xml_base: Option<String>,
    links: Vec<AtomLink>, // (href, rel, type, title)
}

type AtomLink = (String, String, String, Option<String>, Option<u64>);
pub fn parse_opds1_atom(xml: &str, base_url: &Url) -> YomiriResult<OpdsFeed> {
    let mut reader = Reader::new(xml);
    reader.trim_text(true);

    let mut feed_title = String::new();
    let mut feed_base = base_url.clone();
    let mut feed_links: Vec<AtomLink> = Vec::new();
    let mut raw_entries: Vec<RawAtomEntry> = Vec::new();

    let mut in_entry = false;
    let mut in_author = false;
    let mut cur_entry = RawAtomEntry::default();
    let mut cur_tag = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name = local_name(e.name().as_ref());
                if name == "feed" {
                    if let Some(xb) = attr_val(e, "base")
                        && let Ok(resolved) = feed_base.join(&xb)
                    {
                        feed_base = resolved;
                    }
                } else if name == "entry" {
                    in_entry = true;
                    cur_entry = RawAtomEntry {
                        xml_base: attr_val(e, "base"),
                        ..Default::default()
                    };
                } else if in_entry && name == "author" {
                    in_author = true;
                } else if name == "link" {
                    if let Some(tuple) = parse_atom_link_attrs(e) {
                        if in_entry {
                            cur_entry.links.push(tuple);
                        } else {
                            feed_links.push(tuple);
                        }
                    }
                } else {
                    cur_tag = name;
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                if name == "link"
                    && let Some(tuple) = parse_atom_link_attrs(e)
                {
                    if in_entry {
                        cur_entry.links.push(tuple);
                    } else {
                        feed_links.push(tuple);
                    }
                }
            }
            Ok(Event::Text(e)) => {
                let txt = yomiri_xml::unescape(&e)
                    .map(|c| c.into_owned())
                    .unwrap_or_default();
                if txt.is_empty() {
                    continue;
                }
                if !in_entry {
                    if cur_tag == "title" && feed_title.is_empty() {
                        feed_title = txt;
                    }
                } else if in_author {
                    if cur_tag == "name" {
                        cur_entry.authors.push(txt);
                    }
                } else {
                    match cur_tag.as_str() {
                        "id" => cur_entry.id = txt,
                        "rights" => cur_entry.rights = Some(txt),
                        "identifier" if yomiri_models::discovery::edition(&txt).is_some() => {
                            cur_entry.identifier = Some(txt)
                        }
                        "title" => cur_entry.title.push_str(&txt),
                        "summary" => cur_entry.summary.push_str(&txt),
                        "content" => cur_entry.content.push_str(&txt),
                        "publisher" => cur_entry.publisher = Some(txt),
                        "language" => cur_entry.language = Some(txt),
                        "published" | "issued" | "date" => {
                            if cur_entry.published.is_none() {
                                cur_entry.published = Some(txt);
                            }
                        }
                        "updated" => cur_entry.updated = Some(txt),
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(e)) => {
                let txt = String::from_utf8_lossy(e.as_ref()).into_owned();
                if in_entry {
                    match cur_tag.as_str() {
                        "summary" => cur_entry.summary.push_str(&txt),
                        "content" => cur_entry.content.push_str(&txt),
                        "title" => cur_entry.title.push_str(&txt),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name = local_name(e.name().as_ref());
                if name == "entry" {
                    in_entry = false;
                    in_author = false;
                    raw_entries.push(std::mem::take(&mut cur_entry));
                } else if name == "author" {
                    in_author = false;
                }
                cur_tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(YomiriError::ParseError(format!(
                    "Gagal membaca daftar katalog XML: {e}"
                )));
            }
            _ => {}
        }
    }

    let mut search_url = None;
    let mut next_url = None;
    let mut prev_url = None;
    for (href, rel, mime, _title, _) in &feed_links {
        let resolved = resolve_href(&feed_base, href);
        let rel_tokens: Vec<&str> = rel.split_whitespace().collect();
        if rel_tokens.iter().any(|r| r.eq_ignore_ascii_case("search"))
            || mime.to_ascii_lowercase().contains("opensearch")
        {
            if search_url.is_none() {
                search_url = Some(resolved);
            }
        } else if rel_tokens.iter().any(|r| r.eq_ignore_ascii_case("next")) {
            next_url = Some(resolved);
        } else if rel_tokens
            .iter()
            .any(|r| r.eq_ignore_ascii_case("previous") || r.eq_ignore_ascii_case("prev"))
        {
            prev_url = Some(resolved);
        }
    }

    let entries = raw_entries
        .into_iter()
        .map(|re| {
            let entry_base = re
                .xml_base
                .as_deref()
                .and_then(|xb| feed_base.join(xb).ok())
                .unwrap_or_else(|| feed_base.clone());
            build_opds_entry(re, &entry_base)
        })
        .collect();

    Ok(OpdsFeed {
        title: if feed_title.trim().is_empty() {
            "Katalog Buku".to_string()
        } else {
            feed_title.trim().to_string()
        },
        url: base_url.to_string(),
        search_url,
        next_url,
        prev_url,
        entries,
    })
}

fn build_opds_entry(re: RawAtomEntry, base: &Url) -> OpdsEntry {
    let mut cover_url = None;
    let mut thumbnail_url = None;
    let mut navigation_href = None;
    let mut acquisitions = Vec::new();

    let mut page = None;
    for (href, rel, mime, title, bytes) in re.links {
        let resolved = resolve_href(base, &href);
        let base_mime = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let rel_tokens: Vec<String> = rel
            .split_whitespace()
            .map(|r| r.to_ascii_lowercase())
            .collect();

        if rel_tokens.iter().any(|r| {
            r == "http://opds-spec.org/image/thumbnail"
                || r == "http://opds-spec.org/thumbnail"
                || r == "x-stanza-cover-image-thumbnail"
        }) {
            if thumbnail_url.is_none() {
                thumbnail_url = Some(resolved);
            }
            continue;
        }
        if rel_tokens.iter().any(|r| {
            r == "http://opds-spec.org/image"
                || r == "http://opds-spec.org/cover"
                || r == "x-stanza-cover-image"
        }) {
            if cover_url.is_none() {
                cover_url = Some(resolved);
            }
            continue;
        }

        let is_acq_rel = rel_tokens
            .iter()
            .any(|r| r.starts_with("http://opds-spec.org/acquisition"));
        let inferred_ext = infer_book_format_ext(&base_mime, &resolved);

        if base_mime == "text/html"
            && !resolved.starts_with("https://manybooks.net/opds/title_detail/")
        {
            if (is_acq_rel || rel_tokens.iter().any(|r| r == "alternate")) && valid_page(&resolved)
            {
                page = Some(resolved);
            }
            continue;
        }
        if is_acq_rel || inferred_ext.is_some() {
            if inferred_ext.is_some() {
                acquisitions.push(OpdsLink {
                    access: String::new(),
                    token: String::new(),
                    bytes,
                    href: resolved,
                    rel,
                    mime_type: base_mime,
                    title,
                    format_ext: inferred_ext,
                });
            }
            continue;
        }

        // These detail pages return Atom XML despite the HTML type in the search feed.
        let detail = base.host_str() == Some("manybooks.net")
            && resolved.starts_with("https://manybooks.net/opds/title_detail/");
        let is_feed_mime = detail
            || base_mime == "application/atom+xml"
            || base_mime == "application/opds+json"
            || mime.to_ascii_lowercase().contains("profile=opds-catalog");
        let is_nav_rel = rel_tokens.iter().any(|r| {
            r == "subsection"
                || r == "start"
                || r.starts_with("http://opds-spec.org/sort/")
                || r == "http://opds-spec.org/featured"
                || r == "http://opds-spec.org/crawlable"
                || r == "http://opds-spec.org/shelf"
                || r == "http://opds-spec.org/facet"
        });
        if (is_feed_mime || is_nav_rel) && navigation_href.is_none() {
            navigation_href = Some(resolved);
        }
    }

    // Gutenberg search links to book detail feeds with a generic folder
    // icon. Only derive an image on the same public provider for numeric IDs.
    if base
        .as_str()
        .starts_with("https://www.gutenberg.org/ebooks/")
        && let Some(id) = navigation_href
            .as_deref()
            .and_then(|s| s.strip_prefix("https://www.gutenberg.org/ebooks/"))
            .and_then(|s| s.strip_suffix(".opds"))
            .filter(|s| !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit()))
    {
        let image = format!("https://www.gutenberg.org/cache/epub/{id}/pg{id}.cover.medium.jpg");
        thumbnail_url = Some(image.clone());
        cover_url = Some(image);
    }

    if thumbnail_url.is_none() {
        thumbnail_url = cover_url.clone();
    }
    if cover_url.is_none() {
        cover_url = thumbnail_url.clone();
    }

    let raw_desc = if !re.summary.trim().is_empty() {
        re.summary
    } else {
        re.content
    };
    let clean_summary = clean_summary_text(&raw_desc);
    let is_navigation = acquisitions.is_empty() && navigation_href.is_some();

    OpdsEntry {
        discovery: yomiri_models::CatalogDetails {
            rights: re.rights,
            identifier: re.identifier,
            page,
            ..Default::default()
        },
        id: if re.id.trim().is_empty() {
            re.title.clone()
        } else {
            re.id
        },
        title: if re.title.trim().is_empty() {
            "Tanpa Judul".to_string()
        } else {
            re.title.trim().to_string()
        },
        authors: re.authors,
        summary: clean_summary,
        publisher: re.publisher,
        language: re.language,
        published: re.published,
        updated: re.updated,
        cover_url,
        thumbnail_url,
        is_navigation,
        navigation_href,
        acquisitions,
    }
}

// ============================================================================
// OPDS 2.0 JSON Parser
// ============================================================================

pub fn parse_opds2_json(json_str: &str, base_url: &Url) -> YomiriResult<OpdsFeed> {
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| YomiriError::ParseError(format!("Gagal membaca katalog JSON: {e}")))?;

    let title = root
        .get("metadata")
        .and_then(|m| m.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("Katalog Buku")
        .to_string();

    let mut search_url = None;
    let mut next_url = None;
    let mut prev_url = None;
    if let Some(links) = root.get("links").and_then(|v| v.as_array()) {
        for link in links {
            let Some(href) = link.get("href").and_then(|v| v.as_str()) else {
                continue;
            };
            let rel = extract_json_rel(link);
            let resolved = resolve_href(base_url, href);
            if rel.contains("search") && search_url.is_none() {
                search_url = Some(resolved);
            } else if rel.contains("next") {
                next_url = Some(resolved);
            } else if rel.contains("previous") || rel.contains("prev") {
                prev_url = Some(resolved);
            }
        }
    }

    let mut entries = Vec::new();
    // Navigation items
    if let Some(navs) = root.get("navigation").and_then(|v| v.as_array()) {
        for nav in navs {
            let Some(href) = nav.get("href").and_then(|v| v.as_str()) else {
                continue;
            };
            let t = nav
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Bagian")
                .to_string();
            let resolved = resolve_href(base_url, href);
            entries.push(OpdsEntry {
                discovery: Default::default(),
                id: resolved.clone(),
                title: t,
                authors: Vec::new(),
                summary: None,
                publisher: None,
                language: None,
                published: None,
                updated: None,
                cover_url: None,
                thumbnail_url: None,
                is_navigation: true,
                navigation_href: Some(resolved),
                acquisitions: Vec::new(),
            });
        }
    }

    // Publications (top-level + inside groups)
    let mut pub_values = Vec::new();
    if let Some(pubs) = root.get("publications").and_then(|v| v.as_array()) {
        pub_values.extend(pubs.iter());
    }
    if let Some(groups) = root.get("groups").and_then(|v| v.as_array()) {
        for g in groups {
            if let Some(pubs) = g.get("publications").and_then(|v| v.as_array()) {
                pub_values.extend(pubs.iter());
            }
            if let Some(navs) = g.get("navigation").and_then(|v| v.as_array()) {
                for nav in navs {
                    if let Some(href) = nav.get("href").and_then(|v| v.as_str()) {
                        let resolved = resolve_href(base_url, href);
                        entries.push(OpdsEntry {
                            discovery: Default::default(),
                            id: resolved.clone(),
                            title: nav
                                .get("title")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Koleksi")
                                .to_string(),
                            authors: Vec::new(),
                            summary: None,
                            publisher: None,
                            language: None,
                            published: None,
                            updated: None,
                            cover_url: None,
                            thumbnail_url: None,
                            is_navigation: true,
                            navigation_href: Some(resolved),
                            acquisitions: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    for pub_val in pub_values {
        let meta = pub_val.get("metadata").unwrap_or(pub_val);
        let ptitle = meta
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Tanpa Judul")
            .to_string();
        let pid = meta
            .get("identifier")
            .and_then(|v| v.as_str())
            .unwrap_or(&ptitle)
            .to_string();
        let authors = extract_opds2_authors(meta.get("author"));
        let summary = meta
            .get("description")
            .and_then(|v| v.as_str())
            .and_then(clean_summary_text);
        let publisher = meta
            .get("publisher")
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("name").and_then(|n| n.as_str()))
            })
            .map(ToString::to_string);
        let language = meta
            .get("language")
            .and_then(|v| {
                v.as_str().or_else(|| {
                    v.as_array()
                        .and_then(|a| a.first())
                        .and_then(|x| x.as_str())
                })
            })
            .map(ToString::to_string);
        let published = meta
            .get("published")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        let cover_url = pub_val
            .get("images")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|img| img.get("href").and_then(|h| h.as_str()))
            .map(|href| resolve_href(base_url, href));

        let mut acquisitions = Vec::new();
        let mut page = None;
        if let Some(links) = pub_val.get("links").and_then(|v| v.as_array()) {
            for l in links {
                let Some(href) = l.get("href").and_then(|v| v.as_str()) else {
                    continue;
                };
                let resolved = resolve_href(base_url, href);
                let mime = l
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let rel = extract_json_rel(l);
                let restricted = l.pointer("/properties/price").is_some()
                    || l.pointer("/properties/indirectAcquisition").is_some()
                    || l.pointer("/properties/availability/state")
                        .and_then(|v| v.as_str())
                        .is_some_and(|v| v != "available");
                let rel = if restricted {
                    String::from("restricted")
                } else {
                    rel
                };
                if mime == "text/html" {
                    if valid_page(&resolved)
                        && (rel == "alternate"
                            || rel.starts_with("http://opds-spec.org/acquisition"))
                    {
                        page = Some(resolved);
                    }
                    continue;
                }
                if let Some(ext) = infer_book_format_ext(&mime, &resolved) {
                    acquisitions.push(OpdsLink {
                        access: String::new(),
                        token: String::new(),
                        bytes: l.get("length").and_then(|v| v.as_u64()),
                        href: resolved,
                        rel,
                        mime_type: mime,
                        title: l
                            .get("title")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string),
                        format_ext: Some(ext),
                    });
                }
            }
        }

        entries.push(OpdsEntry {
            discovery: yomiri_models::CatalogDetails {
                translator: meta
                    .get("translator")
                    .map(|v| extract_opds2_authors(Some(v)).join(", "))
                    .filter(|s| !s.is_empty()),
                rights: meta
                    .get("rights")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                page,
                ..Default::default()
            },
            id: pid,
            title: ptitle,
            authors,
            summary,
            publisher,
            language,
            published,
            updated: meta
                .get("modified")
                .and_then(|v| v.as_str())
                .map(ToString::to_string),
            cover_url: cover_url.clone(),
            thumbnail_url: cover_url,
            is_navigation: false,
            navigation_href: None,
            acquisitions,
        });
    }

    Ok(OpdsFeed {
        title,
        url: base_url.to_string(),
        search_url,
        next_url,
        prev_url,
        entries,
    })
}

fn extract_json_rel(link: &serde_json::Value) -> String {
    match link.get("rel") {
        Some(serde_json::Value::String(s)) => s.to_ascii_lowercase(),
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn extract_opds2_authors(val: Option<&serde_json::Value>) -> Vec<String> {
    let Some(v) = val else {
        return Vec::new();
    };
    match v {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Object(map) => map
            .get("name")
            .and_then(|n| n.as_str())
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        serde_json::Value::Array(arr) => arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item.get("name").and_then(|n| n.as_str()))
                    .map(ToString::to_string)
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_atom_link_attrs(e: &yomiri_xml::events::BytesStart<'_>) -> Option<AtomLink> {
    let href = attr_val(e, "href")?;
    let rel = attr_val(e, "rel").unwrap_or_default();
    let mime = attr_val(e, "type").unwrap_or_default();
    let title = attr_val(e, "title");
    Some((
        href,
        rel,
        mime,
        title,
        attr_val(e, "length").and_then(|n| n.parse().ok()),
    ))
}

fn attr_val(e: &yomiri_xml::events::BytesStart<'_>, want_local: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        let key = local_name(attr.key.as_ref());
        if key.eq_ignore_ascii_case(want_local) {
            let v = attr
                .normalized_value(yomiri_xml::XmlVersion::Implicit1_0)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| String::from_utf8_lossy(&attr.value).into_owned());
            return Some(v);
        }
    }
    None
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_ascii_lowercase()
}

fn resolve_href(base: &Url, href: &str) -> String {
    base.join(href.trim())
        .map(|u| u.to_string())
        .unwrap_or_else(|_| href.trim().to_string())
}

fn infer_book_format_ext(mime: &str, url_str: &str) -> Option<String> {
    match mime {
        "application/epub+zip" => return Some("epub".to_string()),
        "application/pdf" => return Some("pdf".to_string()),
        "application/x-mobipocket-ebook" => return Some("mobi".to_string()),
        "application/vnd.amazon.ebook" | "application/x-mobi8-ebook" => {
            return Some("azw3".to_string());
        }
        "application/x-fictionbook+xml" | "application/x-fictionbook" => {
            return Some("fb2".to_string());
        }
        "application/vnd.comicbook+zip" | "application/x-cbz" => return Some("cbz".to_string()),
        "application/vnd.comicbook-rar" | "application/x-cbr" => return Some("cbr".to_string()),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            return Some("docx".to_string());
        }
        "application/rtf" | "text/rtf" => return Some("rtf".to_string()),
        "image/vnd.djvu" | "image/x-djvu" => return Some("djvu".to_string()),
        "text/plain" => return Some("txt".to_string()),
        _ => {}
    }

    // Fallback: inspect URL path extension ONLY (ignoring ?query and #fragment)
    let path_only = Url::parse(url_str)
        .ok()
        .map(|u| u.path().to_string())
        .unwrap_or_else(|| {
            url_str
                .split(['?', '#'])
                .next()
                .unwrap_or(url_str)
                .to_string()
        });
    let ext = Path::new(&path_only)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)?;
    if matches!(
        ext.as_str(),
        "epub"
            | "pdf"
            | "mobi"
            | "azw3"
            | "azw"
            | "fb2"
            | "cbz"
            | "cbr"
            | "cbt"
            | "cb7"
            | "docx"
            | "doc"
            | "rtf"
            | "txt"
            | "md"
            | "djvu"
            | "xps"
            | "ofd"
            | "pptx"
            | "chm"
            | "umd"
    ) {
        Some(ext)
    } else {
        None
    }
}

fn clean_summary_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let plain = ammonia::Builder::empty().clean(trimmed).to_string();
    let compact = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        None
    } else {
        Some(compact)
    }
}

fn extract_opensearch_template(xml: &str) -> Option<String> {
    let mut reader = Reader::new(xml);
    let mut fallback = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                if local_name(e.name().as_ref()) == "url" {
                    let ty = attr_val(e, "type").unwrap_or_default().to_ascii_lowercase();
                    if let Some(tpl) = attr_val(e, "template") {
                        if ty.contains("atom") || ty.contains("opds") {
                            return Some(tpl);
                        }
                        if fallback.is_none() {
                            fallback = Some(tpl);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    fallback
}

/// Replaces `{searchTerms}` / `{?query}` and strips optional OpenSearch placeholders like `{count?}`.
#[must_use]
pub fn substitute_search_template(template: &str, encoded_query: &str) -> String {
    let mut s = template
        .replace("{searchTerms}", encoded_query)
        .replace("%7BsearchTerms%7D", encoded_query)
        .replace("{?query}", &format!("?query={encoded_query}"));

    // Strip any remaining optional OpenSearch placeholders `{foo?}`
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('}') {
            let token = &after[..close];
            if token.ends_with('?') {
                rest = &after[close + 1..];
                continue;
            }
        }
        out.push('{');
        rest = after;
    }
    out.push_str(rest);
    s = out;
    s
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_namespaced_opds1_atom_and_strips_optional_opensearch_params() {
        let xml = r#"
        <atom:feed xmlns:atom="http://www.w3.org/2005/Atom" xmlns:dc="http://purl.org/dc/terms/">
          <atom:title>Standard Ebooks</atom:title>
          <atom:link rel="search" type="application/atom+xml" href="/opds/search?q={searchTerms}&amp;count={count?}" />
          <atom:link rel="next" href="/opds/all?page=2" />
          <atom:entry>
            <atom:id>urn:book:1</atom:id>
            <atom:title>Pride and Prejudice</atom:title>
            <atom:author><atom:name>Jane Austen</atom:name></atom:author>
            <atom:summary>&lt;b&gt;Classic&lt;/b&gt; novel.</atom:summary>
            <atom:link rel="http://opds-spec.org/acquisition http://opds-spec.org/acquisition/open-access"
                       type="application/epub+zip; charset=utf-8"
                       href="/ebooks/pride.epub?token=123" />
            <atom:link rel="http://opds-spec.org/image/thumbnail" href="/covers/pride.jpg" />
          </atom:entry>
        </atom:feed>
        "#;

        let base = Url::parse("https://standardebooks.org/opds/all").unwrap();
        let feed = parse_opds1_atom(xml, &base).unwrap();
        assert_eq!(feed.title, "Standard Ebooks");
        assert_eq!(
            feed.next_url.as_deref(),
            Some("https://standardebooks.org/opds/all?page=2")
        );
        assert_eq!(feed.entries.len(), 1);
        let e = &feed.entries[0];
        assert!(!e.is_navigation);
        assert_eq!(e.acquisitions.len(), 1);
        assert_eq!(e.acquisitions[0].format_ext.as_deref(), Some("epub"));
        assert_eq!(e.summary.as_deref(), Some("Classic novel."));

        let resolved_search = substitute_search_template(
            feed.search_url.as_deref().unwrap(),
            &percent_encode_query("jane austen"),
        );
        assert_eq!(
            resolved_search,
            "https://standardebooks.org/opds/search?q=jane%20austen&count="
        );
    }

    #[test]
    fn conflicting_catalog_metadata_is_conservative() {
        let base = Url::parse("https://library.example/opds").unwrap();
        let feed=parse_opds2_json(r#"{"publications":[{"metadata":{"title":"Test","translator":{"name":"Ani"}},"links":[{"rel":"http://opds-spec.org/acquisition/open-access","href":"book.pdf","properties":{"price":{"value":2}}},{"href":"https://library.example/title","type":"text/html","rel":"alternate"}]}]}"#,&base).unwrap();
        let e = &feed.entries[0];
        assert_eq!(e.discovery.translator.as_deref(), Some("Ani"));
        assert!(e.discovery.page.is_some());
        assert_eq!(access(&e.acquisitions[0], base.as_str(), false), "unknown");
    }

    #[test]
    fn classification_requires_explicit_unambiguous_acquisition() {
        let root = "https://library.example/opds";
        let mut link = OpdsLink {
            href: "https://library.example/book.pdf".into(),
            format_ext: Some("pdf".into()),
            ..Default::default()
        };
        for (rel, kind) in [
            ("", "unknown"),
            ("alternate", "unknown"),
            ("http://opds-spec.org/acquisition/buy", "unknown"),
            ("http://opds-spec.org/acquisition/borrow", "borrow"),
            ("http://opds-spec.org/acquisition/sample", "sample"),
            ("http://opds-spec.org/acquisition/open-access", "download"),
        ] {
            link.rel = rel.into();
            assert_eq!(access(&link, root, false), kind);
        }
        link.href = "https://127.0.0.1/book.pdf".into();
        assert_eq!(access(&link, root, false), "unknown");
    }

    #[test]
    fn parses_opds2_json_feed() {
        let json = r#"{
            "metadata": { "title": "OPDS 2 Catalog" },
            "publications": [{
                "metadata": { "title": "Moby-Dick", "author": { "name": "Herman Melville" } },
                "images": [{ "href": "/img/moby.jpg" }],
                "links": [{ "rel": "http://opds-spec.org/acquisition", "type": "application/epub+zip", "href": "/dl/moby.epub" }]
            }]
        }"#;
        let base = Url::parse("https://catalog.example.org/opds2.json").unwrap();
        let feed = parse_opds2_json(json, &base).unwrap();
        assert_eq!(feed.title, "OPDS 2 Catalog");
        assert_eq!(feed.entries.len(), 1);
        assert_eq!(feed.entries[0].authors, vec!["Herman Melville"]);
        assert_eq!(
            feed.entries[0].acquisitions[0].href,
            "https://catalog.example.org/dl/moby.epub"
        );
    }

    #[test]
    fn blocks_ssrf_and_cross_origin_auth_leak() {
        assert!(validate_opds_url("http://169.254.169.254/latest/meta-data", true).is_err());
        assert!(validate_opds_url("http://127.0.0.1:8080/opds", false).is_err());
        assert!(validate_opds_url("http://127.0.0.1:8080/opds", true).is_ok());

        let auth = OpdsAuth {
            catalog_root_url: "https://books.example.com/opds",
            username: "reader",
            password: Some("secret"),
            allow_local_network: false,
        };
        assert!(should_attach_auth(
            &Url::parse("https://books.example.com/dl/1.epub").unwrap(),
            &auth
        ));
        assert!(!should_attach_auth(
            &Url::parse("http://books.example.com/dl/1.epub").unwrap(),
            &auth
        ));
        assert!(!should_attach_auth(
            &Url::parse("https://cdn.other.com/cover.jpg").unwrap(),
            &auth
        ));
    }
}

#[cfg(test)]
mod catalog_regression {
    use super::*;
    #[test]
    fn gutenberg_search_previews_only_book_detail_links() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Search</title>
          <entry><title>Book</title>
            <link rel="subsection" href="/ebooks/1342.opds"/>
            <link rel="http://opds-spec.org/image/thumbnail" href="data:image/png;base64,AA=="/>
          </entry>
          <entry><title>Authors</title>
            <link rel="subsection" href="/ebooks/authors/search.opds/"/>
          </entry>
          </feed>"#;
        let url = Url::parse("https://www.gutenberg.org/ebooks/search.opds/?query=pride").unwrap();
        let feed = parse_opds1_atom(xml, &url).unwrap();
        assert!(feed.entries[0].is_navigation);
        assert_eq!(
            feed.entries[0].thumbnail_url.as_deref(),
            Some("https://www.gutenberg.org/cache/epub/1342/pg1342.cover.medium.jpg")
        );
        assert!(feed.entries[1].thumbnail_url.is_none());
        let other = Url::parse("https://other.example/ebooks/search.opds/").unwrap();
        let feed = parse_opds1_atom(xml, &other).unwrap();
        assert!(
            feed.entries[0]
                .cover_url
                .as_deref()
                .is_none_or(|s| !s.contains("gutenberg.org"))
        );
    }

    #[test]
    fn indonesian_export_encodes_titles() {
        let feed = wikisumber_feed(
            r#"{"query":{"search":[{"title":"Hikayat & kisah/Bab 1","pageid":123}]}}"#,
            "hikayat",
        )
        .unwrap();
        let link = Url::parse(&feed.entries[0].acquisitions[0].href).unwrap();
        assert_eq!(link.host_str(), Some("ws-export.wmcloud.org"));
        assert_eq!(
            link.query_pairs().find(|(k, _)| k == "page").unwrap().1,
            "Hikayat_&_kisah/Bab_1"
        );
    }
    #[test]
    fn preset_validation_never_needs_dns() {
        assert!(validate_opds_url("https://[::1]/", false).is_err());
        assert!(validate_opds_url("https://[::ffff:127.0.0.1]/", false).is_err());
        assert!(validate_opds_url("https://user:pwd@example.org/", false).is_err());
        assert!(validate_opds_url("https://localhost./", false).is_err());
    }
}
