//! Regression tests for full library recovery and portable book exports (A01–A03, A07).
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};
use yomiri_models::{Book, BookFormat, InkLineStyle, InkObject, InkToolKind, PdfInkPage};
use yomiri_storage::StorageEngine;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn library() -> (TempDir, StorageEngine) {
    let dir = tempdir().unwrap();
    let store = StorageEngine::open_in_vault(dir.path()).unwrap();
    (dir, store)
}

fn local_book(store: &StorageEngine, id: &str) -> (Book, PathBuf) {
    let book_file = store.vault().cache_dir().join("fixture.pdf");
    fs::write(&book_file, b"original").unwrap();
    let mut book = Book::new("Fixture", "Test", id, BookFormat::Pdf);
    let path = store
        .vault()
        .import_book_file(&book.id, "pdf", &book_file)
        .unwrap();
    book.local_path = Some(path.to_string_lossy().into_owned());
    book.file_size = 8;
    store.upsert_book(&book).unwrap();
    (book, path)
}

fn ink(book: &Book, index: u32) -> PdfInkPage {
    PdfInkPage {
        book_id: book.id.clone(),
        page_index: index,
        items: vec![InkObject::Stroke {
            id: format!("stroke-{index}"),
            tool: InkToolKind::Pen,
            color: "#e53131".into(),
            opacity: 1.0,
            width_norm: 0.004,
            dash: InkLineStyle::Solid,
            points: vec![[0.1, 0.2, 0.5], [0.3, 0.4, 0.6]],
        }],
        updated_at: None,
    }
}

#[test]
fn snapshot_is_not_a_full_backup_even_without_local_books() {
    let (_dir, source) = library();
    let (_dest, target) = library();
    let (existing, _) = local_book(&target, "existing");
    let snapshot = source.create_snapshot(3).unwrap();
    let path = source.vault().snapshots_dir().join(&snapshot.file_name);
    assert!(target.restore_full_vault_backup(&path).is_err());
    assert!(target.get_book(&existing.id).unwrap().is_some());
    assert!(target.list_snapshots().unwrap().is_empty());
    source.restore_snapshot(&snapshot.file_name).unwrap();
}

#[test]
fn missing_local_books_abort_export_and_preserve_previous_archive() {
    let (dir, store) = library();
    let (_, first) = local_book(&store, "first");
    let (_, second) = local_book(&store, "second");
    let dest = dir.path().join("library.zip");
    store.export_full_vault_backup(&dest).unwrap();
    let original = fs::read(&dest).unwrap();
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
    let err = store.export_full_vault_backup(&dest).unwrap_err();
    assert!(err.to_string().contains("2 buku"), "{err}");
    assert_eq!(fs::read(&dest).unwrap(), original);
}

fn rewrite(source: &Path, dest: &Path, legacy: bool, change: Option<&[u8]>) {
    let mut input = ZipArchive::new(File::open(source).unwrap()).unwrap();
    let mut zip = ZipWriter::new(File::create(dest).unwrap());
    for i in 0..input.len() {
        let mut entry = input.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        if legacy && name == "yomiri-backup.json" {
            continue;
        }
        if name.starts_with("books/") && change == Some(&[]) {
            continue;
        }
        zip.start_file(name.clone(), SimpleFileOptions::default())
            .unwrap();
        if name.starts_with("books/")
            && let Some(bytes) = change
        {
            zip.write_all(bytes).unwrap();
        } else {
            std::io::copy(&mut entry, &mut zip).unwrap();
        }
    }
    zip.finish().unwrap();
}

#[test]
fn legacy_and_new_full_backups_require_matching_files_before_replacing_anything() {
    let (dir, source) = library();
    let dictionary = source.vault().dicts_dir().join("sample");
    fs::create_dir(&dictionary).unwrap();
    fs::write(dictionary.join("index.txt"), b"dictionary").unwrap();
    // The import fingerprint of "original".
    let (book, _) = local_book(&source, "919c8b643b7133116b02fc0d9bb7df3f");
    let full = dir.path().join("full.zip");
    source.export_full_vault_backup(&full).unwrap();
    let copy = dir.path().join("copy.zip");
    for legacy in [true, false] {
        let (_dest, target) = library();
        let (keep, keep_path) = local_book(&target, "existing");
        let same_name = target.vault().books_dir().join(format!("{}.pdf", book.id));
        fs::write(&same_name, b"previous").unwrap();
        for bytes in [b"".as_slice(), b"modified", b"short"] {
            rewrite(&full, &copy, legacy, Some(bytes));
            assert!(
                target.restore_full_vault_backup(&copy).is_err(),
                "legacy={legacy} bytes={bytes:?}"
            );
            assert!(target.get_book(&keep.id).unwrap().is_some());
            assert_eq!(fs::read(&keep_path).unwrap(), b"original");
            assert_eq!(fs::read(&same_name).unwrap(), b"previous");
            assert!(target.list_snapshots().unwrap().is_empty());
            assert!(!target.vault().dicts_dir().join("sample").exists());
        }
        rewrite(&full, &copy, legacy, None);
        target.restore_full_vault_backup(&copy).unwrap();
        assert_eq!(fs::read(&same_name).unwrap(), b"original");
        assert_eq!(
            fs::read(target.vault().dicts_dir().join("sample/index.txt")).unwrap(),
            b"dictionary"
        );
    }
}

#[test]
fn empty_and_remote_only_libraries_round_trip() {
    let (dir, source) = library();
    let full = dir.path().join("full.zip");
    let copy = dir.path().join("copy.zip");
    for remote in [false, true] {
        if remote {
            source
                .upsert_book(&Book::new("Remote", "Author", "remote", BookFormat::Epub))
                .unwrap();
        }
        source.export_full_vault_backup(&full).unwrap();
        for legacy in [true, false] {
            rewrite(&full, &copy, legacy, None);
            let (_dest, target) = library();
            target.restore_full_vault_backup(&copy).unwrap();
            let books = target.list_books(false).unwrap();
            assert_eq!(books.len(), usize::from(remote));
            assert!(books.iter().all(|book| book.local_path.is_none()));
        }
    }
}

#[test]
fn same_size_substitution_is_detected_even_for_a_book_without_an_import_fingerprint() {
    let (dir, store) = library();
    local_book(&store, "old-id");
    let full = dir.path().join("full.zip");
    store.export_full_vault_backup(&full).unwrap();
    let changed = dir.path().join("changed.zip");
    rewrite(&full, &changed, false, Some(b"modified"));
    let (_dest, target) = library();
    assert!(target.restore_full_vault_backup(&changed).is_err());
    assert!(target.list_books(false).unwrap().is_empty());
}

#[test]
fn corrupt_ink_reports_page_and_keeps_existing_hdz() {
    let (dir, store) = library();
    let (book, _) = local_book(&store, "ink");
    for index in [0, 48] {
        store.save_pdf_ink_page(&ink(&book, index)).unwrap();
    }
    let dest = dir.path().join("book.hdz");
    store.export_book_hdz(&book.id, &dest).unwrap();
    let original = fs::read(&dest).unwrap();
    let conn = rusqlite::Connection::open(store.vault().database_path()).unwrap();
    assert_eq!(
        conn.execute(
            "UPDATE notes SET range_json='{' WHERE content_format='ink_svg' AND chapter_index=48",
            []
        )
        .unwrap(),
        1
    );
    let err = store.export_book_hdz(&book.id, &dest).unwrap_err();
    assert!(err.to_string().contains("49"), "{err}");
    assert_eq!(fs::read(&dest).unwrap(), original);
    assert!(store.get_pdf_ink_page(&book.id, 48).is_err());
}

#[test]
fn portable_ink_round_trip_preserves_strokes_and_omits_cleared_pages() {
    let (dir, store) = library();
    let (book, _) = local_book(&store, "ink");
    for index in [0, 2, 48] {
        store.save_pdf_ink_page(&ink(&book, index)).unwrap();
    }
    store.clear_pdf_ink_page(&book.id, 2).unwrap();
    let dest = dir.path().join("book.hdz");
    store.export_book_hdz(&book.id, &dest).unwrap();
    let (_other, target) = library();
    let id = target.import_book_hdz(&dest).unwrap().book_id.unwrap();
    let pages = target.list_pdf_ink_pages_for_book(&id).unwrap();
    assert_eq!(pages.len(), 2);
    for (page, index) in pages.iter().zip([0, 48]) {
        assert_eq!(page.page_index, index);
        assert_eq!(
            serde_json::to_value(&page.items).unwrap(),
            serde_json::to_value(ink(&book, index).items).unwrap()
        );
    }
}

#[cfg(windows)]
#[test]
fn source_or_destination_lock_keeps_previous_hdz_byte_identical() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, store) = library();
    let (book, path) = local_book(&store, "locked");
    let dest = dir.path().join("book.hdz");
    store.export_book_hdz(&book.id, &dest).unwrap();
    let original = fs::read(&dest).unwrap();
    for file in [&path, &dest] {
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(file)
            .unwrap();
        let result = store.export_book_hdz(&book.id, &dest);
        drop(locked);
        assert!(result.is_err());
        assert_eq!(fs::read(&dest).unwrap(), original);
    }
}

#[test]
fn changed_source_fails_export_and_full_marker_is_rejected_by_snapshot_restore() {
    let (dir, store) = library();
    let (_, path) = local_book(&store, "919c8b643b7133116b02fc0d9bb7df3f");
    let full = dir.path().join("full.zip");
    store.export_full_vault_backup(&full).unwrap();
    let good = fs::read(&full).unwrap();
    fs::write(path, b"modified").unwrap();
    assert!(store.export_full_vault_backup(&full).is_err());
    assert_eq!(fs::read(&full).unwrap(), good);
    fs::copy(full, store.vault().snapshots_dir().join("full.zip")).unwrap();
    assert!(store.restore_snapshot("full.zip").is_err());
}

#[test]
fn exports_cannot_replace_a_live_book_or_include_their_own_output() {
    let (_dir, store) = library();
    let (book, path) = local_book(&store, "sample");
    assert!(store.export_book_hdz(&book.id, &path).is_err());
    assert!(
        store
            .export_full_vault_backup(&store.vault().books_dir().join("self.zip"))
            .is_err()
    );
    assert!(
        store
            .export_full_vault_backup(&store.vault().database_path())
            .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), b"original");
    assert!(store.get_book(&book.id).unwrap().is_some());
}

#[test]
fn active_ink_missing_items_is_not_treated_as_a_clear() {
    let (dir, store) = library();
    let (book, _) = local_book(&store, "active-ink");
    store.save_pdf_ink_page(&ink(&book, 2)).unwrap();
    let conn = rusqlite::Connection::open(store.vault().database_path()).unwrap();
    conn.execute("UPDATE notes SET range_json=json_remove(range_json,'$.items') WHERE content_format='ink_svg'",[]).unwrap();
    let dest = dir.path().join("no-ink.hdz");
    let err = store.export_book_hdz(&book.id, &dest).unwrap_err();
    assert!(err.to_string().contains("halaman 3"));
    assert!(!dest.exists());
}

#[test]
fn restore_settings_without_replacing_destination_identity_or_integrations() {
    for full in [false, true] {
        let (dir, dest) = library();
        let (other_dir, other) = library();
        let source = if full { &other } else { &dest };
        let mut prefs = source.get_settings().unwrap();
        prefs.custom_book_css = "p { line-height: 2; }".into();
        prefs.daily_goal_minutes = 20;
        source.save_settings(&prefs).unwrap();
        let mut integrations = source.get_integrations_config().unwrap();
        integrations.anki_deck_name = "source".into();
        source.save_integrations_config(&integrations).unwrap();
        let source_id = source.get_or_create_device_id().unwrap();

        let archive = other_dir.path().join("library.zip");
        let snapshot = if full {
            source.export_full_vault_backup(&archive).unwrap();
            None
        } else {
            Some(source.create_snapshot(3).unwrap())
        };
        let device = dest.get_or_create_device_id().unwrap();
        if full {
            assert_ne!(device, source_id);
        }
        integrations.anki_deck_name = "destination".into();
        dest.save_integrations_config(&integrations).unwrap();
        let mut lock = dest.get_app_lock_config().unwrap();
        lock.idle_timeout_minutes = 17;
        dest.save_app_lock_config(&lock).unwrap();
        let mut changed = dest.get_settings().unwrap();
        changed.custom_book_css.clear();
        dest.save_settings(&changed).unwrap();
        if let Some(snapshot) = snapshot {
            dest.restore_snapshot(&snapshot.file_name).unwrap();
        } else {
            dest.restore_full_vault_backup(&archive).unwrap();
        }
        let mut restored = dest.get_settings().unwrap();
        assert_eq!(restored.daily_goal_minutes, 20);
        restored.daily_goal_minutes = 45;
        dest.save_settings(&restored).unwrap();
        drop(dest);

        let reopened = StorageEngine::open_in_vault(dir.path()).unwrap();
        let latest = reopened.get_settings().unwrap();
        assert_eq!(latest.daily_goal_minutes, 45);
        assert_eq!(latest.custom_book_css, prefs.custom_book_css);
        assert_eq!(reopened.get_or_create_device_id().unwrap(), device);
        assert_eq!(
            reopened.get_integrations_config().unwrap().anki_deck_name,
            "destination"
        );
        assert_eq!(
            reopened.get_app_lock_config().unwrap().idle_timeout_minutes,
            17
        );
    }
}

#[test]
fn large_hdz_streams_and_excess_metadata_leaves_destination_untouched() {
    let (dir, source) = library();
    let (book, path) = local_book(&source, "large");
    let size = 32 * 1024 * 1024;
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(size)
        .unwrap();
    let package = dir.path().join("large.hdz");
    source.export_book_hdz(&book.id, &package).unwrap();
    let (_dest, store) = library();
    let id = store.import_book_hdz(&package).unwrap().book_id.unwrap();
    let target = store.vault().books_dir().join(format!("{id}.pdf"));
    assert_eq!(fs::metadata(&target).unwrap().len(), size);

    let invalid = dir.path().join("excess.hdz");
    let mut zip = ZipWriter::new(File::create(&invalid).unwrap());
    zip.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    for _ in 0..257 {
        zip.write_all(&[b' '; 65536]).unwrap();
    }
    zip.finish().unwrap();
    assert!(
        store
            .inspect_book_hdz(&invalid)
            .unwrap_err()
            .to_string()
            .contains("HDZ")
    );
    assert!(store.import_book_hdz(&invalid).is_err());
    assert_eq!(fs::metadata(target).unwrap().len(), size);
    assert_eq!(fs::read_dir(store.vault().books_dir()).unwrap().count(), 1);
}

#[test]
fn large_catalog_keeps_book_ids_and_ink_across_restore_and_restart() {
    let (dir, source) = library();
    let (book, _) = local_book(&source, "annotated");
    for page in 0..100 {
        source.save_pdf_ink_page(&ink(&book, page)).unwrap();
    }
    for i in 1..1000 {
        let key = format!("catalog-{i}");
        source
            .upsert_book(&Book::new(&key, "Test", &key, BookFormat::Epub))
            .unwrap();
    }
    let archive = dir.path().join("catalog.zip");
    source.export_full_vault_backup(&archive).unwrap();
    let (dest, target) = library();
    target.restore_full_vault_backup(&archive).unwrap();
    drop(target);
    let reopened = StorageEngine::open_in_vault(dest.path()).unwrap();
    assert_eq!(reopened.list_books(false).unwrap().len(), 1000);
    let pages = reopened.list_pdf_ink_pages_for_book(&book.id).unwrap();
    assert_eq!(pages.len(), 100);
    assert!(
        pages
            .iter()
            .any(|p| p.page_index == 48 && p.items.len() == 1)
    );
}
