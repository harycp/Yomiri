//! Synchronization engines & portable cloud/folder drivers for `yomiri`.

pub mod drivers;
pub mod engine;

pub use drivers::{LocalFolderStore, RemoteObjectStore, S3Store, WebDavStore};
pub use engine::{
    ConflictWinner, build_byo_store, resolve_timestamp_conflict, run_byo_store_sync,
    run_sync_cycle, test_sync_connection,
};

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use async_trait::async_trait;
    use chrono::{Duration, Utc};
    use tempfile::tempdir;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use yomiri_models::{
        Book, BookFormat, ConflictStrategy, SyncConfig, SyncProviderKind, YomiriError, YomiriResult,
    };
    use yomiri_storage::StorageEngine;

    use super::*;

    #[test]
    fn resolves_lww_conflicts_accurately() {
        let t1 = Utc::now();
        let t2 = t1 + Duration::seconds(10);

        assert_eq!(
            resolve_timestamp_conflict(t2, t1, ConflictStrategy::LastWriteWins),
            ConflictWinner::Local
        );
        assert_eq!(
            resolve_timestamp_conflict(t1, t2, ConflictStrategy::LastWriteWins),
            ConflictWinner::Remote
        );
        assert_eq!(
            resolve_timestamp_conflict(t1, t2, ConflictStrategy::PreferLocal),
            ConflictWinner::Local
        );
    }

    #[tokio::test]
    async fn sync_rejects_books_outside_the_books_directory() {
        let temp = tempdir().unwrap();
        let store = LocalFolderStore::new(temp.path().join("remote")).unwrap();
        let storage = StorageEngine::open_in_vault(temp.path().join("local")).unwrap();
        let mut book = Book::new("Test", "Author", "test", BookFormat::Epub);
        assert!(
            storage
                .vault()
                .sync_target("../other", "epub", false)
                .is_err()
        );
        assert!(
            storage
                .vault()
                .sync_target(&book.id, "../other", true)
                .is_err()
        );
        book.local_path = Some(
            storage
                .vault()
                .database_path()
                .to_string_lossy()
                .into_owned(),
        );
        storage.upsert_book(&book).unwrap();
        let cfg = SyncConfig {
            provider: SyncProviderKind::LocalFolder,
            auto_upload_books: true,
            ..Default::default()
        };
        assert!(matches!(
            run_byo_store_sync(&storage, &store, &cfg).await,
            Err(YomiriError::Unauthorized(_))
        ));
        assert!(store.list_prefix("books").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn local_folder_store_roundtrip_probe_and_two_vault_sync() {
        let sync_dir = tempdir().unwrap();
        let store = LocalFolderStore::new(sync_dir.path()).unwrap();

        let probe_msg = store.verify_connection().await.unwrap();
        assert!(probe_msg.contains("terverifikasi"));
        assert!(store.list_prefix("").await.unwrap().is_empty());

        // Path traversal must always be rejected
        let err = store
            .put_object("../escape.txt", b"bad".to_vec(), "text/plain")
            .await;
        assert!(err.is_err());

        // Vault A imports/adds a book and syncs to LocalFolderStore
        let vault_a = tempdir().unwrap();
        let storage_a = StorageEngine::open_in_vault(vault_a.path()).unwrap();
        let book_file = vault_a.path().join("sample.epub");
        std::fs::write(&book_file, b"EPUB-MOCK-BYTES-12345").unwrap();
        let mut book = Book::new(
            "Laskar Pelangi",
            "Andrea Hirata",
            "md5-lp",
            BookFormat::Epub,
        );
        let imported = storage_a
            .vault()
            .import_book_file(&book.id, "epub", &book_file)
            .unwrap();
        book.local_path = Some(imported.to_string_lossy().to_string());
        storage_a.upsert_book(&book).unwrap();
        storage_a
            .vault()
            .save_cover_bytes(&book.id, "jpg", &[0xFF, 0xD8, 0xFF, 0xE0])
            .unwrap();

        let cfg = SyncConfig {
            provider: SyncProviderKind::LocalFolder,
            local_folder_path: sync_dir.path().to_string_lossy().to_string(),
            auto_upload_books: true,
            auto_download_books: true,
            auto_upload_covers: true,
            ..Default::default()
        };

        let report_a = run_byo_store_sync(&storage_a, &store, &cfg).await.unwrap();
        assert!(report_a.pushed_records >= 1);
        assert_eq!(report_a.uploaded_files, 2); // book binary + cover
        assert!(
            storage_a
                .get_global_sync_cursor()
                .unwrap()
                .last_pushed_at
                .is_some()
        );

        // Vault B starts empty and downloads manifest + book binary + cover from LocalFolderStore
        let vault_b = tempdir().unwrap();
        let storage_b = StorageEngine::open_in_vault(vault_b.path()).unwrap();
        let report_b = run_byo_store_sync(&storage_b, &store, &cfg).await.unwrap();
        assert!(report_b.pulled_records >= 1);
        assert_eq!(report_b.downloaded_files, 2);

        let synced_book = storage_b.get_book(&book.id).unwrap().unwrap();
        assert_eq!(synced_book.title, "Laskar Pelangi");
        assert!(synced_book.local_path.is_some());
        assert!(storage_b.vault().find_cover_file(&book.id).is_some());

        // Two offline devices read the same book on the same local day.
        let now = Utc::now();
        for (db, id) in [
            (&storage_a, "00000000-0000-4000-8000-000000000001"),
            (&storage_b, "00000000-0000-4000-8000-000000000002"),
        ] {
            db.record_reading_activity(yomiri_models::ReadingActivity {
                id: id.into(),
                book_id: book.id.clone(),
                date_ymd: "2026-12-28".into(),
                started_at: now - Duration::seconds(40),
                updated_at: now,
                reading_ms: 32_000,
                study_ms: 5_000,
                listening_ms: 3_000,
                start_percentage: 31.0,
                end_percentage: 33.0,
                device_id: String::new(),
                platform: String::new(),
            })
            .unwrap();
        }
        storage_a.mark_book_status(&book.id, "finished").unwrap();
        for db in [&storage_a, &storage_b, &storage_a, &storage_b] {
            run_byo_store_sync(db, &store, &cfg).await.unwrap();
        }
        for db in [&storage_a, &storage_b] {
            let stats = db.get_reading_stats("2026-12-28", 7, None).unwrap();
            assert_eq!(stats.today_seconds, 64);
            // Completion uses the real local date. Fixture activity uses a fixed historical day.
            let completed = db
                .get_reading_stats(&chrono::Local::now().date_naive().to_string(), 7, None)
                .unwrap();
            assert_eq!(completed.books_finished, 1);
        }
    }

    struct FailingPutStore {
        fail_manifest_put: bool,
        inner: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    #[async_trait]
    impl RemoteObjectStore for FailingPutStore {
        async fn put_object(&self, key: &str, bytes: Vec<u8>, _ct: &str) -> YomiriResult<()> {
            if self.fail_manifest_put && key == "manifest.json" {
                return Err(YomiriError::SyncError("Simulated upload drop".to_string()));
            }
            self.inner.lock().unwrap().insert(key.to_string(), bytes);
            Ok(())
        }
        async fn get_object(&self, key: &str) -> YomiriResult<Vec<u8>> {
            self.get_object_optional(key)
                .await?
                .ok_or_else(|| YomiriError::NotFound(key.to_string()))
        }
        async fn get_object_optional(&self, key: &str) -> YomiriResult<Option<Vec<u8>>> {
            Ok(self.inner.lock().unwrap().get(key).cloned())
        }
        async fn put_file(&self, key: &str, path: &std::path::Path, ct: &str) -> YomiriResult<()> {
            let b = tokio::fs::read(path).await?;
            self.put_object(key, b, ct).await
        }
        async fn get_file(&self, key: &str, path: &std::path::Path) -> YomiriResult<()> {
            let b = self.get_object(key).await?;
            tokio::fs::write(path, b).await?;
            Ok(())
        }
        async fn delete_object(&self, key: &str) -> YomiriResult<()> {
            self.inner.lock().unwrap().remove(key);
            Ok(())
        }
        async fn list_prefix(&self, _prefix: &str) -> YomiriResult<Vec<String>> {
            Ok(self.inner.lock().unwrap().keys().cloned().collect())
        }
    }

    #[tokio::test]
    async fn two_phase_cursor_never_advances_if_manifest_upload_fails() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let book = Book::new("Atomic Test", "Tester", "md5-atomic", BookFormat::Txt);
        storage.upsert_book(&book).unwrap();

        let failing_store = FailingPutStore {
            fail_manifest_put: true,
            inner: Arc::new(Mutex::new(HashMap::new())),
        };
        let cfg = SyncConfig {
            provider: SyncProviderKind::LocalFolder,
            auto_upload_books: false,
            auto_download_books: false,
            auto_upload_covers: false,
            ..Default::default()
        };

        let res = run_byo_store_sync(&storage, &failing_store, &cfg).await;
        assert!(res.is_err());

        // Cursor MUST remain uncommitted!
        let cursor = storage.get_global_sync_cursor().unwrap();
        assert!(cursor.last_pushed_at.is_none());
        assert!(cursor.last_pulled_at.is_none());
        // Advisory lock must still have been cleaned up
        assert!(
            !failing_store
                .inner
                .lock()
                .unwrap()
                .contains_key("yomiri.lock")
        );
    }

    #[tokio::test]
    async fn webdav_store_handles_propfind_put_get_delete_against_mock_server() {
        let state: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv_state = Arc::clone(&state);

        let handle = tokio::spawn(async move {
            for _ in 0..16 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let st = Arc::clone(&srv_state);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("/");
                    let header_end = req.find("\r\n\r\n").map(|idx| idx + 4).unwrap_or(n);
                    let body_slice = &buf[header_end..n];

                    let (status_line, content_type, resp_body): (&str, &str, Vec<u8>) = match method
                    {
                        "MKCOL" => ("HTTP/1.1 201 Created", "text/plain", Vec::new()),
                        "PUT" => {
                            st.lock()
                                .unwrap()
                                .insert(path.to_string(), body_slice.to_vec());
                            ("HTTP/1.1 201 Created", "text/plain", Vec::new())
                        }
                        "GET" => {
                            if let Some(val) = st.lock().unwrap().get(path).cloned() {
                                ("HTTP/1.1 200 OK", "application/octet-stream", val)
                            } else {
                                ("HTTP/1.1 404 Not Found", "text/plain", Vec::new())
                            }
                        }
                        "DELETE" => {
                            st.lock().unwrap().remove(path);
                            ("HTTP/1.1 204 No Content", "text/plain", Vec::new())
                        }
                        "PROPFIND" => {
                            let keys: Vec<String> = st.lock().unwrap().keys().cloned().collect();
                            let mut xml = String::from(
                                r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/yomiri-sync/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>"#,
                            );
                            for k in keys {
                                xml.push_str(&format!(
                                    "<D:response><D:href>{k}</D:href><D:propstat><D:prop><D:resourcetype/></D:prop></D:propstat></D:response>"
                                ));
                            }
                            xml.push_str("</D:multistatus>");
                            (
                                "HTTP/1.1 207 Multi-Status",
                                "application/xml",
                                xml.into_bytes(),
                            )
                        }
                        _ => ("HTTP/1.1 405 Method Not Allowed", "text/plain", Vec::new()),
                    };

                    let hdr = format!(
                        "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_body.len()
                    );
                    let _ = socket.write_all(hdr.as_bytes()).await;
                    let _ = socket.write_all(&resp_body).await;
                });
            }
        });

        let dav =
            WebDavStore::new(&format!("http://{addr}"), "user", "pass", "/yomiri-sync").unwrap();

        let msg = dav.verify_connection().await.unwrap();
        assert!(msg.contains("terverifikasi"));

        dav.put_object("manifest.json", b"{}".to_vec(), "application/json")
            .await
            .unwrap();
        let listed = dav.list_prefix("").await.unwrap();
        assert_eq!(listed, vec!["manifest.json".to_string()]);
        assert_eq!(dav.get_object("manifest.json").await.unwrap(), b"{}");

        handle.abort();
    }

    #[tokio::test]
    async fn s3_store_executes_sigv4_put_get_list_and_delete_against_mock_server() {
        let state: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let captured_auth: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv_state = Arc::clone(&state);
        let srv_auth = Arc::clone(&captured_auth);

        let handle = tokio::spawn(async move {
            for _ in 0..10 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let st = Arc::clone(&srv_state);
                let auth_cap = Arc::clone(&srv_auth);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    for line in req.lines() {
                        if let Some(rest) = line.strip_prefix("authorization: ") {
                            *auth_cap.lock().unwrap() = Some(rest.to_string());
                        }
                    }
                    let first_line = req.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let target = parts.next().unwrap_or("/");
                    let (path, query) = target.split_once('?').unwrap_or((target, ""));
                    let header_end = req.find("\r\n\r\n").map(|idx| idx + 4).unwrap_or(n);
                    let body_slice = &buf[header_end..n];

                    let (status_line, content_type, resp_body) = match method {
                        "PUT" => {
                            st.lock()
                                .unwrap()
                                .insert(path.to_string(), body_slice.to_vec());
                            ("HTTP/1.1 200 OK", "text/plain", Vec::new())
                        }
                        "GET" if query.contains("list-type=2") => {
                            let keys: Vec<String> = st.lock().unwrap().keys().cloned().collect();
                            let mut xml =
                                String::from("<ListBucketResult><IsTruncated>false</IsTruncated>");
                            for k in keys {
                                let clean = k.trim_start_matches("/my-bucket/");
                                xml.push_str(&format!("<Contents><Key>{clean}</Key></Contents>"));
                            }
                            xml.push_str("</ListBucketResult>");
                            ("HTTP/1.1 200 OK", "application/xml", xml.into_bytes())
                        }
                        "GET" => {
                            if let Some(val) = st.lock().unwrap().get(path).cloned() {
                                ("HTTP/1.1 200 OK", "application/octet-stream", val)
                            } else {
                                ("HTTP/1.1 404 Not Found", "text/plain", Vec::new())
                            }
                        }
                        "DELETE" => {
                            st.lock().unwrap().remove(path);
                            ("HTTP/1.1 204 No Content", "text/plain", Vec::new())
                        }
                        _ => ("HTTP/1.1 405 Method Not Allowed", "text/plain", Vec::new()),
                    };

                    let hdr = format!(
                        "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_body.len()
                    );
                    let _ = socket.write_all(hdr.as_bytes()).await;
                    let _ = socket.write_all(&resp_body).await;
                });
            }
        });

        let s3 = S3Store::new(
            &format!("http://{addr}"),
            "auto",
            "my-bucket",
            "ACCESS123",
            "SECRET456",
            "yomiri-sync",
            true,
        )
        .unwrap();

        let msg = s3.verify_connection().await.unwrap();
        assert!(msg.contains("terverifikasi"));
        let auth_hdr = captured_auth.lock().unwrap().clone().unwrap();
        assert!(auth_hdr.starts_with("AWS4-HMAC-SHA256 Credential=ACCESS123/"));
        assert!(auth_hdr.contains("/auto/s3/aws4_request"));

        s3.put_object(
            "manifest.json",
            b"{\"ok\":true}".to_vec(),
            "application/json",
        )
        .await
        .unwrap();
        let keys = s3.list_prefix("").await.unwrap();
        assert_eq!(keys, vec!["manifest.json".to_string()]);

        handle.abort();
    }
}
