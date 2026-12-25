//! Streaming in-book full-text search across any `BookDocument` implementation.

use serde::{Deserialize, Serialize};

use crate::BookDocument;

/// A single full-text match inside a book section, carrying surrounding context for preview.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookSearchMatch {
    pub section_index: usize,
    pub section_title: String,
    pub snippet: String,
    pub match_text: String,
    /// Zero-based occurrence index of the query inside the section's plain text.
    pub occurrence_in_section: usize,
}

/// Performs a case-insensitive full-text scan across all sections of a `BookDocument`,
/// returning up to `max_results` contextual snippets.
#[must_use]
pub fn search_document(
    doc: &dyn BookDocument,
    query: &str,
    max_results: usize,
) -> Vec<BookSearchMatch> {
    let trimmed = query.trim();
    if trimmed.is_empty() || max_results == 0 {
        return Vec::new();
    }

    let query_lower = trimmed.to_lowercase();
    let sections = doc.sections();
    let mut results = Vec::new();

    for sec in sections {
        if results.len() >= max_results {
            break;
        }
        let Ok(plain) = doc.extract_plain_text(sec.index) else {
            continue;
        };
        if plain.is_empty() {
            continue;
        }

        let section_title = sec
            .title
            .clone()
            .unwrap_or_else(|| format!("Bagian {}", sec.index + 1));

        // Build lowercase copy alongside a character-index map so non-ASCII case folding
        // never panics on byte boundaries.
        let chars: Vec<char> = plain.chars().collect();
        let lower_chars: Vec<char> = chars
            .iter()
            .map(|c| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        let needle: Vec<char> = query_lower.chars().collect();
        if needle.is_empty() || lower_chars.len() < needle.len() {
            continue;
        }

        let mut pos = 0usize;
        let mut occurrence = 0usize;
        while pos + needle.len() <= lower_chars.len() {
            if lower_chars[pos..pos + needle.len()] == needle[..] {
                let start = pos.saturating_sub(45);
                let end = (pos + needle.len() + 65).min(chars.len());
                let mut snippet = String::with_capacity((end - start) + 6);
                if start > 0 {
                    snippet.push('…');
                }
                for ch in &chars[start..end] {
                    snippet.push(*ch);
                }
                if end < chars.len() {
                    snippet.push('…');
                }

                let match_text: String = chars[pos..pos + needle.len()].iter().collect();

                results.push(BookSearchMatch {
                    section_index: sec.index,
                    section_title: section_title.clone(),
                    snippet: snippet.trim().to_string(),
                    match_text,
                    occurrence_in_section: occurrence,
                });

                occurrence += 1;
                if results.len() >= max_results {
                    break;
                }
                pos += needle.len();
            } else {
                pos += 1;
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;

    use crate::engines::txt::TxtDocument;

    use super::*;

    #[test]
    fn finds_case_insensitive_matches_with_snippets() {
        let mut tmp = NamedTempFile::new().unwrap();
        writeln!(
            tmp,
            "Chapter 1\nRust menjadikan mesin pembaca e-book sangat cepat dan hemat memori.\n"
        )
        .unwrap();
        writeln!(
            tmp,
            "Chapter 2\nPencarian teks di RUST juga bekerja lintas bab secara streaming."
        )
        .unwrap();

        let doc = TxtDocument::open(tmp.path()).unwrap();
        let hits = search_document(&doc, "rust", 20);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].section_index, 0);
        assert_eq!(hits[1].section_index, 1);
        assert!(hits[0].snippet.contains("Rust"));
        assert!(hits[1].snippet.contains("RUST"));
    }
}
