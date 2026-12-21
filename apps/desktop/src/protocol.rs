//! Zero-copy `haread://` custom URI protocol handler with CORS preflight and HTTP 206 byte-range streaming.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
};

use haread_formats::guess_mime_type;
use haread_storage::StorageEngine;
use tauri::http::{self, HeaderValue, Method, Request, Response, StatusCode};

use crate::{
    dict_session::DictSessionPool,
    session::{
        BookSessionPool, default_protocol_origin, load_rewritten_section, resolve_book_vault_path,
    },
};

/// Handles all requests routed to the `haread://` custom protocol:
/// - `/cover/<book_id>`
/// - `/font/<file_name>`
/// - `/dict/<dict_id>/asset/<asset_key>`
/// - `/book/<book_id>/section/<index>`
/// - `/book/<book_id>/asset/<relative_path>`
/// - `/book/<book_id>/page/<index>`
/// - `/book/<book_id>/raw` (supports `HEAD` and HTTP `206 Partial Content` byte ranges)
pub fn handle_haread_protocol(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    dict_pool: &DictSessionPool,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    if request.method() == Method::OPTIONS {
        return preflight_response();
    }

    let is_head = request.method() == Method::HEAD;
    let raw_path = percent_decode(request.uri().path());
    let segments: Vec<&str> = raw_path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    let mut resp = match segments.as_slice() {
        ["cover", book_id] => serve_cover(storage, book_id),
        ["font", file_name] => serve_font(storage, file_name),
        ["dict", dict_id, "asset", rest @ ..] if !rest.is_empty() => {
            let asset_key = rest.join("/");
            serve_dict_asset(storage, dict_pool, dict_id, &asset_key)
        }
        ["book", book_id, "section", idx_str] => serve_section(storage, pool, book_id, idx_str),
        ["book", book_id, "page", idx_str] => serve_fixed_page(storage, pool, book_id, idx_str),
        ["book", book_id, "raw"] => serve_raw_book(storage, book_id, request),
        ["book", book_id, "asset", rest @ ..] if !rest.is_empty() => {
            let asset_path = rest.join("/");
            serve_asset(storage, pool, book_id, &asset_path)
        }
        _ => error_response(
            StatusCode::NOT_FOUND,
            &format!("Route haread:// tidak dikenal: {raw_path}"),
        ),
    };

    if is_head {
        resp.body_mut().clear();
    }
    resp
}

fn serve_cover(storage: &StorageEngine, book_id: &str) -> Response<Vec<u8>> {
    let Some(cover_path) = storage.vault().find_cover_file(book_id) else {
        return error_response(StatusCode::NOT_FOUND, "Cover tidak ditemukan");
    };
    match fs::read(&cover_path) {
        Ok(bytes) => {
            let mime = guess_mime_type(&cover_path.to_string_lossy());
            // Use short revalidation cache so updated covers refresh immediately
            ok_response_with_cache(bytes, mime, Some("public, max-age=300"))
        }
        Err(err) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Gagal membaca cover: {err}"),
        ),
    }
}

fn serve_font(storage: &StorageEngine, file_name: &str) -> Response<Vec<u8>> {
    let Some(font_path) = storage.vault().find_font_file(file_name) else {
        return error_response(StatusCode::NOT_FOUND, "Berkas font tidak ditemukan");
    };
    match fs::read(&font_path) {
        Ok(bytes) => {
            let mime = guess_mime_type(&font_path.to_string_lossy());
            ok_response(bytes, mime, true)
        }
        Err(err) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Gagal membaca font: {err}"),
        ),
    }
}

fn serve_dict_asset(
    storage: &StorageEngine,
    dict_pool: &DictSessionPool,
    dict_id: &str,
    asset_key: &str,
) -> Response<Vec<u8>> {
    let handle = match dict_pool.get_or_open(storage, dict_id) {
        Ok(h) => h,
        Err(err) => return error_response(StatusCode::NOT_FOUND, &err.to_string()),
    };
    match handle.load_asset(asset_key) {
        Ok(asset) => ok_response(asset.data, &asset.mime_type, true),
        Err(err) => error_response(StatusCode::NOT_FOUND, &err.to_string()),
    }
}

fn serve_section(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    idx_str: &str,
) -> Response<Vec<u8>> {
    let Ok(index) = idx_str.parse::<usize>() else {
        return error_response(StatusCode::BAD_REQUEST, "Index section tidak valid");
    };
    match load_rewritten_section(storage, pool, book_id, index, default_protocol_origin()) {
        Ok(payload) => ok_response(payload.html.into_bytes(), "text/html; charset=utf-8", false),
        Err(err) => error_response(StatusCode::NOT_FOUND, &err.to_string()),
    }
}

fn serve_asset(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    asset_path: &str,
) -> Response<Vec<u8>> {
    let doc = match pool.get_or_open(storage, book_id) {
        Ok(d) => d,
        Err(err) => return error_response(StatusCode::NOT_FOUND, &err.to_string()),
    };
    match doc.load_asset(asset_path) {
        Ok(asset) => ok_response(asset.data, &asset.mime_type, true),
        Err(err) => error_response(StatusCode::NOT_FOUND, &err.to_string()),
    }
}

fn serve_fixed_page(
    storage: &StorageEngine,
    pool: &BookSessionPool,
    book_id: &str,
    idx_str: &str,
) -> Response<Vec<u8>> {
    let Ok(page) = idx_str.parse::<usize>() else {
        return error_response(StatusCode::BAD_REQUEST, "Index halaman tidak valid");
    };
    let doc = match pool.get_or_open(storage, book_id) {
        Ok(d) => d,
        Err(err) => return error_response(StatusCode::NOT_FOUND, &err.to_string()),
    };
    match doc.render_fixed_page(page, 1.0) {
        Ok(rendered) => ok_response(rendered.image_bytes, &rendered.mime_type, true),
        Err(err) => error_response(StatusCode::NOT_FOUND, &err.to_string()),
    }
}

fn serve_raw_book(
    storage: &StorageEngine,
    book_id: &str,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let path = match resolve_book_vault_path(storage, book_id) {
        Ok(p) => p,
        Err(err) => return error_response(StatusCode::NOT_FOUND, &err.to_string()),
    };
    let mime = guess_mime_type(&path.to_string_lossy());

    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(err) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("Gagal membuka berkas buku: {err}"),
            );
        }
    };

    let total_len = match file.metadata() {
        Ok(m) => m.len(),
        Err(err) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("Gagal membaca metadata berkas buku: {err}"),
            );
        }
    };

    if request.method() == Method::HEAD {
        return with_cors_headers(
            Response::builder()
                .status(StatusCode::OK)
                .header(http::header::CONTENT_TYPE, mime)
                .header(http::header::CONTENT_LENGTH, total_len.to_string())
                .header(
                    http::header::ACCEPT_RANGES,
                    HeaderValue::from_static("bytes"),
                ),
        )
        .body(Vec::new())
        .unwrap_or_else(|_| Response::new(Vec::new()));
    }

    if let Some(range_val) = request
        .headers()
        .get(http::header::RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if total_len == 0 {
            return range_not_satisfiable_response(0);
        }
        if let Some((start, end)) = parse_http_byte_range(range_val, total_len) {
            let slice_len = end - start + 1;
            let Ok(cap) = usize::try_from(slice_len) else {
                return error_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "Rentang byte melebihi batas memori",
                );
            };
            if let Err(err) = file.seek(SeekFrom::Start(start)) {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Gagal melakukan seek berkas buku: {err}"),
                );
            }
            let mut buf = Vec::with_capacity(cap);
            if let Err(err) = file.take(slice_len).read_to_end(&mut buf) {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Gagal membaca slice berkas buku: {err}"),
                );
            }
            let content_range = format!("bytes {start}-{end}/{total_len}");
            return with_cors_headers(
                Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(http::header::CONTENT_TYPE, mime)
                    .header(http::header::CONTENT_LENGTH, buf.len().to_string())
                    .header(http::header::CONTENT_RANGE, content_range)
                    .header(
                        http::header::ACCEPT_RANGES,
                        HeaderValue::from_static("bytes"),
                    ),
            )
            .body(buf)
            .unwrap_or_else(|_| Response::new(Vec::new()));
        }
        return range_not_satisfiable_response(total_len);
    }

    let mut bytes = Vec::with_capacity(usize::try_from(total_len).unwrap_or(0));
    if let Err(err) = file.read_to_end(&mut bytes) {
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Gagal membaca berkas buku: {err}"),
        );
    }

    with_cors_headers(
        Response::builder()
            .status(StatusCode::OK)
            .header(http::header::CONTENT_TYPE, mime)
            .header(http::header::CONTENT_LENGTH, bytes.len().to_string())
            .header(
                http::header::ACCEPT_RANGES,
                HeaderValue::from_static("bytes"),
            )
            .header(
                http::header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
    )
    .body(bytes)
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// Parses a single HTTP `Range: bytes=<start>-<end>` header against `total_len` (`> 0`).
/// Returns inclusive `(start, end)` indices when satisfiable.
fn parse_http_byte_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        // Suffix byte range: `bytes=-N`
        let suffix_len = end_str.parse::<u64>().ok()?;
        if suffix_len == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix_len);
        return Some((start, total_len - 1));
    }

    let start = start_str.parse::<u64>().ok()?;
    if start >= total_len {
        return None;
    }

    let end = if end_str.is_empty() {
        total_len - 1
    } else {
        end_str.parse::<u64>().ok()?.min(total_len - 1)
    };

    if start > end {
        return None;
    }
    Some((start, end))
}

fn with_cors_headers(builder: http::response::Builder) -> http::response::Builder {
    builder
        .header(
            http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        )
        .header(
            http::header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, HEAD, OPTIONS"),
        )
        .header(
            http::header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Range, Content-Type, Accept, Origin, If-Range"),
        )
        .header(
            http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("Content-Length, Content-Range, Accept-Ranges"),
        )
}

fn preflight_response() -> Response<Vec<u8>> {
    with_cors_headers(
        Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(http::header::CONTENT_LENGTH, HeaderValue::from_static("0")),
    )
    .body(Vec::new())
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn range_not_satisfiable_response(total_len: u64) -> Response<Vec<u8>> {
    with_cors_headers(
        Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(http::header::CONTENT_RANGE, format!("bytes */{total_len}"))
            .header(http::header::CONTENT_LENGTH, HeaderValue::from_static("0")),
    )
    .body(Vec::new())
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn ok_response(body: Vec<u8>, content_type: &str, cacheable: bool) -> Response<Vec<u8>> {
    let cache = if cacheable {
        Some("public, max-age=86400")
    } else {
        None
    };
    ok_response_with_cache(body, content_type, cache)
}

fn ok_response_with_cache(
    body: Vec<u8>,
    content_type: &str,
    cache_control: Option<&'static str>,
) -> Response<Vec<u8>> {
    let mut builder = with_cors_headers(
        Response::builder()
            .status(StatusCode::OK)
            .header(http::header::CONTENT_TYPE, content_type)
            .header(http::header::CONTENT_LENGTH, body.len().to_string()),
    );
    if let Some(cc) = cache_control {
        builder = builder.header(http::header::CACHE_CONTROL, HeaderValue::from_static(cc));
    }
    builder
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn error_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    let body = message.as_bytes().to_vec();
    with_cors_headers(
        Response::builder()
            .status(status)
            .header(http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(http::header::CONTENT_LENGTH, body.len().to_string()),
    )
    .body(body)
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
