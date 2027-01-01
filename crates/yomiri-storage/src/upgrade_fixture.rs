//! Upgrade evidence shared by the temporary SQLite test and disposable Windows runners.
use crate::{LocalVault, StorageEngine};
use md5::{Digest, Md5};
use rusqlite::{Connection, OpenFlags, params};
use std::fs;
use yomiri_models::UserSettings;

const ID: &str = "cb6c38ac-0933-49e8-b550-6d50a7d67990";
const STAMP: &str = "2026-12-28T08:09:10Z";

fn pdf() -> Vec<u8> {
    use std::fmt::Write;
    let kids = (5..65).map(|i| format!("{i} 0 R ")).collect::<String>();
    let stream = "BT /F 16 Tf 50 650 Td (Yomiri QA) Tj ET\n";
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Count 60 /Kids [{kids}] >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
    ];
    objects.extend((0..60).map(|_| "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R /Resources << /Font << /F 3 0 R >> >> >>".to_owned()));
    let mut data = "%PDF-1.4\n".to_owned();
    let count = objects.len() + 1;
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for (index, object) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", data.len()).unwrap();
        writeln!(data, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let offset = data.len();
    writeln!(
        data,
        "{table}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    data.into_bytes()
}

fn check_schema(vault: &LocalVault, expected: i64) {
    // Never migrate the database from the verifier. The installed app must do that.
    let db = Connection::open_with_flags(vault.database_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    let version: i64 = db
        .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(version, expected);
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

fn seed(vault: &LocalVault) {
    check_schema(vault, 9);
    let mut db = Connection::open(vault.database_path()).unwrap();
    let tx = db.transaction().unwrap();
    assert_eq!(
        tx.query_row("SELECT count(*) FROM books", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let bytes = pdf();
    let source = tempfile::NamedTempFile::new().unwrap();
    fs::write(source.path(), &bytes).unwrap();
    let path = vault.import_book_file(ID, "pdf", source.path()).unwrap();
    let path = vault.validate_child_path(&path).unwrap();
    tx.execute("INSERT INTO books(id,title,md5,format,page_count,file_size,local_path,added_at,updated_at) VALUES(?1,'Island',?2,'pdf',60,?3,?4,?5,?5)",
        params![ID,format!("{:x}",Md5::digest(&bytes)),i64::try_from(bytes.len()).unwrap(),path.to_str().unwrap(),STAMP]).unwrap();
    let prefs = UserSettings {
        daily_goal_minutes: 37,
        ..Default::default()
    };
    tx.execute("INSERT OR REPLACE INTO kv_settings(key,value_json,updated_at) VALUES('user_settings',?1,?2)",params![serde_json::to_string(&prefs).unwrap(),STAMP]).unwrap();
    tx.execute("INSERT INTO reading_progress(book_id,page,chapter_index,percentage,updated_at) VALUES(?1,49,48,81.67,?2)",[ID,STAMP]).unwrap();
    tx.execute("INSERT INTO bookmarks(id,book_id,label,created_at,updated_at) VALUES('marker',?1,'Island 49',?2,?2)",[ID,STAMP]).unwrap();
    tx.execute("INSERT INTO notes(id,book_id,chapter_index,note_content,created_at,updated_at) VALUES('comment',?1,48,'Review',?2,?2)",[ID,STAMP]).unwrap();
    let ink = serde_json::json!({"book_id":ID,"page_index":48,"items":[{"kind":"stroke","id":"stroke49","tool":"pen","color":"#222222","opacity":1.0,"width_norm":0.01,"dash":"solid","points":[[0.1,0.2,0.5],[0.5,0.6,0.8]]}]});
    tx.execute("INSERT INTO notes(id,book_id,chapter_index,content_format,range_json,created_at,updated_at) VALUES('ink',?1,48,'ink_svg',?2,?3,?3)",params![ID,ink.to_string(),STAMP]).unwrap();
    tx.execute("INSERT INTO ocr_pages(book_id,page_index,engine,lang,plain_text,updated_at) VALUES(?1,48,'local','ind','Pulau',?2)",[ID,STAMP]).unwrap();
    tx.execute(
        "INSERT INTO ocr_pages_fts(book_id,page_index,plain_text) VALUES(?1,48,'Pulau')",
        [ID],
    )
    .unwrap();
    tx.commit().unwrap();
}

fn verify(vault: &LocalVault) {
    check_schema(vault, 10);
    let store = StorageEngine::open_in_vault(vault.database_path().parent().unwrap()).unwrap();
    let book = store.get_book(ID).unwrap().unwrap();
    assert_eq!(book.id, ID);
    let path = vault
        .validate_child_path(std::path::Path::new(book.local_path.as_ref().unwrap()))
        .unwrap();
    assert_eq!(fs::read(path).unwrap(), pdf());
    let p = store.get_reading_progress(ID).unwrap().unwrap();
    assert_eq!((p.page, p.chapter_index), (49, 48));
    assert_eq!(
        store.get_note("comment").unwrap().unwrap().note_content,
        "Review"
    );
    assert_eq!(
        store.list_bookmarks(Some(ID)).unwrap()[0].label,
        "Island 49"
    );
    assert_eq!(
        store.get_ocr_page(ID, 48).unwrap().unwrap().plain_text,
        "Pulau"
    );
    assert_eq!(store.get_settings().unwrap().daily_goal_minutes, 37);
    let ink = store.get_pdf_ink_page(ID, 48).unwrap();
    assert_eq!(ink.items.len(), 1);
    assert_eq!(
        serde_json::to_value(&ink.items[0]).unwrap()["id"],
        "stroke49"
    );
}

#[test]
fn migrate_and_reopen_page_49() {
    let temp = tempfile::tempdir().unwrap();
    let vault = LocalVault::open(temp.path()).unwrap();
    let db = Connection::open(vault.database_path()).unwrap();
    super::migrate_through_v6(&db).unwrap();
    for sql in [
        include_str!("reading_v7.sql"),
        include_str!("reading_v8.sql"),
        include_str!("discovery_v9.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    drop(db);
    seed(&vault);
    drop(StorageEngine::open_in_vault(temp.path()).unwrap());
    verify(&vault);
    verify(&vault);
}

#[cfg(windows)]
#[test]
#[ignore = "only the Windows installer workflow uses the isolated runner profile"]
fn installed_reader_upgrade() {
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("app.yomiri.reader/vault");
    assert!(root.join("yomiri.db").is_file());
    let vault = LocalVault::open(root).unwrap();
    match std::env::var("YOMIRI_UPGRADE_STEP").as_deref() {
        Ok("seed") => seed(&vault),
        Ok("verify") => verify(&vault),
        _ => panic!("missing step"),
    }
}
