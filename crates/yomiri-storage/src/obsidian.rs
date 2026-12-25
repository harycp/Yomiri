//! Idempotent Obsidian / Local Markdown folder exporter.
//!
//! Writes one `.md` file per book with optional YAML frontmatter (`title`, `author`, `isbn`,
//! `source: yomiri`, `tags`, `updated`) and preserves any manual notes added by the user
//! outside the `<!-- yomiri:start --> ... <!-- yomiri:end -->` managed block via atomic
//! `.tmp` + rename writes.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
};

use chrono::Utc;
use yomiri_models::{
    Book, YomiriError, YomiriResult, Note, NoteContentFormat, NoteFilter, ObsidianExportReport,
};

use crate::StorageEngine;

const MANAGED_START: &str = "<!-- yomiri:start -->";
const MANAGED_END: &str = "<!-- yomiri:end -->";

impl StorageEngine {
    /// Exports notes/highlights for one book (or all books with notes when `book_id` is `None`)
    /// into a target local folder (e.g. an Obsidian vault folder).
    pub fn export_notes_to_obsidian_folder(
        &self,
        folder: &Path,
        book_id: Option<&str>,
        include_frontmatter: bool,
    ) -> YomiriResult<ObsidianExportReport> {
        if !folder.exists() {
            fs::create_dir_all(folder)?;
        }
        if !folder.is_dir() {
            return Err(YomiriError::ValidationError(
                "Lokasi folder Markdown tidak valid".to_string(),
            ));
        }

        let books = self.list_books(false)?;
        let book_map: HashMap<String, Book> =
            books.into_iter().map(|b| (b.id.clone(), b)).collect();

        let all_notes = self.list_notes(&NoteFilter {
            book_id: book_id.map(str::to_string),
            sort_by: Some("progress_asc".to_string()),
            ..Default::default()
        })?;

        let mut by_book: HashMap<String, Vec<Note>> = HashMap::new();
        for note in all_notes {
            if note.content_format == NoteContentFormat::InkSvg {
                continue;
            }
            by_book.entry(note.book_id.clone()).or_default().push(note);
        }

        // If syncing a single book that now has 0 notes, still update its file if it exists
        if let Some(bid) = book_id {
            by_book.entry(bid.to_string()).or_default();
        }

        let mut files_written = 0usize;
        let mut notes_exported = 0usize;

        for (bid, notes) in by_book {
            let Some(book) = book_map.get(&bid) else {
                continue;
            };
            let file_stem = sanitize_obsidian_filename(&book.title);
            let target_path = folder.join(format!("{file_stem}.md"));

            if notes.is_empty() && !target_path.exists() {
                continue;
            }

            let managed_body = render_book_obsidian_markdown(book, &notes, include_frontmatter);
            let final_content = if target_path.is_file() {
                if let Ok(existing) = fs::read_to_string(&target_path) {
                    merge_managed_block(&existing, &managed_body)
                } else {
                    managed_body
                }
            } else {
                managed_body
            };

            atomic_write_text(&target_path, &final_content)?;
            files_written += 1;
            notes_exported += notes.len();
        }

        Ok(ObsidianExportReport {
            files_written,
            notes_exported,
            folder: folder.to_string_lossy().into_owned(),
        })
    }
}

fn render_book_obsidian_markdown(book: &Book, notes: &[Note], include_frontmatter: bool) -> String {
    let mut out = String::new();
    let now = Utc::now().format("%Y-%m-%d").to_string();

    if include_frontmatter {
        let mut all_tags = BTreeSet::new();
        for n in notes {
            for t in &n.tags {
                let clean = t.trim();
                if !clean.is_empty() {
                    all_tags.insert(clean.to_string());
                }
            }
        }
        out.push_str("---\n");
        out.push_str(&format!("title: \"{}\"\n", escape_yaml(&book.title)));
        if !book.author.trim().is_empty() {
            out.push_str(&format!("author: \"{}\"\n", escape_yaml(&book.author)));
        }
        if let Some(isbn) = book.isbn.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!("isbn: \"{}\"\n", escape_yaml(isbn)));
        }
        out.push_str("source: yomiri\n");
        out.push_str(&format!("updated: {now}\n"));
        if !all_tags.is_empty() {
            out.push_str("tags:\n");
            for tag in all_tags {
                out.push_str(&format!("  - \"{}\"\n", escape_yaml(&tag)));
            }
        }
        out.push_str("---\n\n");
    }

    out.push_str(MANAGED_START);
    out.push('\n');
    out.push_str(&format!("# {}\n\n", book.title));
    if !book.author.trim().is_empty() {
        out.push_str(&format!("**Penulis:** {}  \n", book.author));
    }
    out.push_str(&format!("**Jumlah catatan:** {}\n\n", notes.len()));

    let mut last_chapter = String::new();
    for note in notes {
        let chapter = if note.chapter_title.trim().is_empty() {
            "Catatan".to_string()
        } else {
            note.chapter_title.trim().to_string()
        };
        if chapter != last_chapter {
            out.push_str(&format!("## {chapter}\n\n"));
            last_chapter = chapter;
        }
        if !note.quote_text.trim().is_empty() {
            for line in note.quote_text.trim().lines() {
                out.push_str(&format!("> {line}\n"));
            }
            out.push('\n');
        }
        if !note.note_content.trim().is_empty() {
            out.push_str(note.note_content.trim());
            out.push_str("\n\n");
        }
        let mut meta_parts = vec![format!("{:.1}%", note.percentage)];
        meta_parts.push(note.created_at.format("%Y-%m-%d").to_string());
        if !note.tags.is_empty() {
            let tag_str = note
                .tags
                .iter()
                .map(|t| format!("#{}", t.trim().replace(' ', "_")))
                .collect::<Vec<_>>()
                .join(" ");
            meta_parts.push(tag_str);
        }
        out.push_str(&format!("*{}*\n\n---\n\n", meta_parts.join(" · ")));
    }

    out.push_str(MANAGED_END);
    out.push('\n');
    out
}

fn merge_managed_block(existing: &str, fresh: &str) -> String {
    if let (Some(start_idx), Some(end_idx)) =
        (existing.find(MANAGED_START), existing.find(MANAGED_END))
        && end_idx >= start_idx
    {
        // Preserve any user-written notes after MANAGED_END
        let user_tail = &existing[end_idx + MANAGED_END.len()..];
        let mut merged = fresh.to_string();
        if !user_tail.trim().is_empty() {
            if !merged.ends_with("\n\n") {
                merged.push('\n');
            }
            merged.push_str(user_tail.trim_start_matches('\n'));
        }
        return merged;
    }
    fresh.to_string()
}

fn atomic_write_text(path: &Path, content: &str) -> YomiriResult<()> {
    let tmp_name = format!(
        ".{}.yomiri.tmp",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("export")
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, content.as_bytes())?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        // Windows rename onto existing file fallback
        if path.exists() {
            let _ = fs::remove_file(path);
            fs::rename(&tmp_path, path).map_err(|e| YomiriError::IoError(e.to_string()))?;
        } else {
            let _ = fs::remove_file(&tmp_path);
            return Err(YomiriError::IoError(err.to_string()));
        }
    }
    Ok(())
}

fn escape_yaml(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

fn sanitize_obsidian_filename(title: &str) -> String {
    let cleaned: String = title
        .trim()
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    let limited: String = trimmed.chars().take(100).collect();
    if limited.is_empty() {
        "Tanpa Judul".to_string()
    } else {
        limited
    }
}

#[cfg(test)]
mod tests {
    use yomiri_models::{BookFormat, HighlightStyle};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn exports_idempotent_obsidian_markdown_and_preserves_user_notes() {
        let dir = tempdir().unwrap();
        let storage = StorageEngine::open_in_vault(dir.path()).unwrap();
        let vault_md = dir.path().join("obsidian");

        let book = Book::new(
            "Laskar Pelangi",
            "Andrea Hirata",
            "md5-lp",
            BookFormat::Epub,
        );
        storage.upsert_book(&book).unwrap();

        let now = Utc::now();
        let note = Note {
            id: uuid::Uuid::new_v4().to_string(),
            book_id: book.id.clone(),
            user_id: None,
            chapter_title: "Bab 1".to_string(),
            chapter_index: 0,
            quote_text: "Bermimpilah karena Tuhan akan memeluk mimpi-mimpi itu.".to_string(),
            cfi: None,
            range_json: "{}".to_string(),
            note_content: "Kutipan favorit.".to_string(),
            content_format: NoteContentFormat::Markdown,
            percentage: 12.5,
            highlight_style: HighlightStyle::Background,
            color_hex: "#fef3cd".to_string(),
            tags: vec!["Inspirasi".to_string()],
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        storage.upsert_note(&note).unwrap();

        let rep = storage
            .export_notes_to_obsidian_folder(&vault_md, Some(&book.id), true)
            .unwrap();
        assert_eq!(rep.files_written, 1);
        assert_eq!(rep.notes_exported, 1);

        let md_path = vault_md.join("Laskar Pelangi.md");
        let mut content = fs::read_to_string(&md_path).unwrap();
        assert!(content.contains("source: yomiri"));
        assert!(content.contains("Bermimpilah"));

        // Append manual Obsidian user note outside managed markers
        content.push_str("\n## Catatan Pribadi Saya\nTetap aman saat re-sync.\n");
        fs::write(&md_path, &content).unwrap();

        let rep2 = storage
            .export_notes_to_obsidian_folder(&vault_md, Some(&book.id), true)
            .unwrap();
        assert_eq!(rep2.files_written, 1);
        let merged = fs::read_to_string(&md_path).unwrap();
        assert!(merged.contains("Tetap aman saat re-sync."));
        assert_eq!(merged.matches("Bermimpilah").count(), 1);
    }
}
