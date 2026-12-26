//! Automated Clean Architecture boundary & HTTP envelope contract verification tests.

use std::{
    fs,
    path::{Path, PathBuf},
};

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::Value;
use tower::ServiceExt;
use yomiri_server::{AppState, build_router, config::AppConfig};

fn src_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Strips line comments (`//`), block comments (`/* */`), and string literals (`"..."`)
/// so boundary checks inspect executable Rust code only.
fn strip_comments_and_strings(source: &str) -> String {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }

    out
}

fn find_forbidden_tokens(source: &str, forbidden: &[&str]) -> Vec<String> {
    let cleaned = strip_comments_and_strings(source);
    let mut violations = Vec::new();
    for (line_idx, line) in cleaned.lines().enumerate() {
        for &needle in forbidden {
            if line.contains(needle) {
                violations.push(format!(
                    "line {} contains forbidden dependency `{needle}`: {}",
                    line_idx + 1,
                    line.trim()
                ));
            }
        }
    }
    violations
}

fn assert_dir_forbids(dir: &Path, forbidden: &[&str], layer_name: &str) {
    let mut files = Vec::new();
    collect_rs_files(dir, &mut files);
    assert!(
        !files.is_empty(),
        "Expected at least one .rs file in {layer_name} ({})",
        dir.display()
    );

    let mut all_violations = Vec::new();
    for file in files {
        let content = fs::read_to_string(&file).expect("read source file");
        for v in find_forbidden_tokens(&content, forbidden) {
            all_violations.push(format!("{}: {v}", file.display()));
        }
    }

    assert!(
        all_violations.is_empty(),
        "Clean Architecture boundary violation(s) in {layer_name}:\n{}",
        all_violations.join("\n")
    );
}

#[test]
fn domain_layer_has_zero_framework_or_driver_coupling() {
    assert_dir_forbids(
        &src_root().join("domain"),
        &[
            "axum",
            "tower",
            "hyper",
            "http::",
            "sqlx",
            "redis",
            "reqwest",
            "crate::modules",
        ],
        "domain/",
    );
}

#[test]
fn error_package_has_zero_http_or_database_coupling() {
    assert_dir_forbids(
        &src_root().join("pkg").join("error"),
        &["axum", "sqlx", "redis"],
        "pkg/error/",
    );
}

#[test]
fn module_layers_respect_hexagonal_boundaries() {
    let modules_dir = src_root().join("modules");
    let entries = fs::read_dir(&modules_dir).expect("read modules/");
    let mut checked_slices = 0usize;

    for entry in entries.flatten() {
        let slice_path = entry.path();
        if !slice_path.is_dir() {
            continue;
        }
        checked_slices += 1;

        let usecase_dir = slice_path.join("usecase");
        if usecase_dir.is_dir() {
            assert_dir_forbids(
                &usecase_dir,
                &[
                    "axum",
                    "tower",
                    "hyper",
                    "http::",
                    "sqlx",
                    "redis",
                    "::handler",
                ],
                "modules/*/usecase/",
            );
        }

        let handler_dir = slice_path.join("handler");
        if handler_dir.is_dir() {
            assert_dir_forbids(
                &handler_dir,
                &["sqlx", "redis", "::repository"],
                "modules/*/handler/",
            );
        }

        let repository_dir = slice_path.join("repository");
        if repository_dir.is_dir() {
            assert_dir_forbids(
                &repository_dir,
                &["axum", "tower", "hyper", "::handler", "::usecase"],
                "modules/*/repository/",
            );
        }
    }

    assert!(
        checked_slices >= 4,
        "Expected at least 4 vertical slices (auth, mail, media, system)"
    );
}

#[test]
fn boundary_scanner_catches_real_imports_and_ignores_comments() {
    let benign = r#"
        // axum::Router mentioned in a doc comment must not trigger
        /* sqlx::PgPool in block comment must not trigger */
        pub const LABEL: &str = "axum sqlx redis";
        pub struct CleanDto { pub name: String }
    "#;
    assert!(find_forbidden_tokens(benign, &["axum", "sqlx", "redis"]).is_empty());

    let offending = r#"
        use axum::Json;
        pub fn bad() {}
    "#;
    let hits = find_forbidden_tokens(offending, &["axum"]);
    assert_eq!(hits.len(), 1);
}

#[tokio::test]
async fn health_and_ready_endpoints_return_unified_envelope_and_correlation_id() {
    let state = AppState::from_config(AppConfig::from_env().expect("config")).expect("state");
    let app = build_router(state);

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("health response");

    assert_eq!(health_resp.status(), StatusCode::OK);
    let corr_header = health_resp
        .headers()
        .get("x-correlation-id")
        .and_then(|v| v.to_str().ok())
        .expect("x-correlation-id header must be present")
        .to_string();
    assert!(!corr_header.is_empty());

    let body = to_bytes(health_resp.into_body(), 1024 * 64)
        .await
        .expect("body");
    let json: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["success"], true);
    assert_eq!(json["code"], 200);
    assert_eq!(json["status"], "OK");
    assert_eq!(json["correlationId"], corr_header);
    assert_eq!(json["data"]["service"], "yomiri-server");
    assert_eq!(json["data"]["mediaStorage"], "cloudinary");
    assert_eq!(json["data"]["binaryStorage"], "backblaze_b2");

    let custom_id = "trace_yomiri_12345";
    let ready_resp = app
        .oneshot(
            Request::builder()
                .uri("/ready")
                .header("x-correlation-id", custom_id)
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("ready response");

    assert_eq!(ready_resp.status(), StatusCode::OK);
    assert_eq!(
        ready_resp
            .headers()
            .get("x-correlation-id")
            .and_then(|v| v.to_str().ok()),
        Some(custom_id)
    );
    let bytes = to_bytes(ready_resp.into_body(), 8192).await.expect("body");
    let ready: serde_json::Value = serde_json::from_slice(&bytes).expect("ready JSON");
    assert!(ready["data"]["b2Configured"].is_boolean());
}

#[tokio::test]
async fn storage_routes_and_legacy_clients_receive_scoped_b2_urls() {
    use yomiri_server::{config::B2Config, pkg::security::jwt::issue_access_token};

    let mut cfg = AppConfig::from_env().expect("config");
    cfg.jwt.access_secret = "isolated-signing-key-for-router-tests".into();
    cfg.b2 = Some(B2Config {
        region: "eu-central-003".into(),
        bucket: "test-books".into(),
        access_key_id: "example-id".into(),
        secret_access_key: "private-example-key".into(),
    });
    let user = uuid::Uuid::now_v7();
    let token = issue_access_token(user, "test@example.invalid", &cfg.jwt.access_secret, 60)
        .expect("test token");
    let app = build_router(AppState::from_config(cfg).expect("state"));
    for provider in ["b2", "r2"] {
        for (action, method) in [("upload", "PUT"), ("download", "GET")] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/storage/{provider}-presign-{action}"))
                        .header("authorization", format!("Bearer {token}"))
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"bookId":"sample","extension":"epub"}"#))
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 8192).await.expect("body");
            let json: Value = serde_json::from_slice(&bytes).expect("JSON");
            assert!(!json.to_string().contains("private-example-key"));
            let data: yomiri_models::B2PresignResponse =
                serde_json::from_value(json["data"].clone()).expect("client contract");
            assert_eq!(data.method, method);
            assert_eq!(data.object_key, format!("users/{user}/books/sample.epub"));
            assert!(
                data.url
                    .starts_with("https://s3.eu-central-003.backblazeb2.com/test-books/")
            );
        }
    }
}

#[tokio::test]
async fn protected_media_endpoint_rejects_missing_bearer_token_with_envelope() {
    let state = AppState::from_config(AppConfig::from_env().expect("config")).expect("state");
    let app = build_router(state);

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/media/cloudinary-sign")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"bookId":"0193a89a-1000-7000-8000-000000000001"}"#,
                ))
                .expect("req"),
        )
        .await
        .expect("response");

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(resp.into_body(), 1024 * 64).await.expect("body");
    let json: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["success"], false);
    assert_eq!(json["code"], 401);
    assert_eq!(json["status"], "UNAUTHORIZED");
    assert!(json["data"].is_null());
}
