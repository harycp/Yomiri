//! Edition identifiers, local search and private library rules.
use serde::{Deserialize, Serialize};

/// Validate both check digits and normalize legacy ISBNs to the Bookland namespace.
pub fn isbn(raw: &str) -> Option<String> {
    let raw = raw.trim().to_ascii_uppercase();
    let digits: String = raw
        .trim_start_matches("URN:ISBN:")
        .trim_start_matches("ISBN-13:")
        .trim_start_matches("ISBN-10:")
        .trim_start_matches("ISBN:")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if !digits.is_ascii() {
        return None;
    }
    let base = match digits.len() {
        10 => {
            let mut sum = 0;
            for (i, c) in digits.chars().enumerate() {
                let d = if c == 'X' && i == 9 {
                    10
                } else {
                    c.to_digit(10)?
                };
                sum += d * (10 - i as u32);
            }
            if sum % 11 != 0 {
                return None;
            }
            format!("978{}", &digits[..9])
        }
        13 if digits.starts_with("978") || digits.starts_with("979") => digits[..12].to_owned(),
        _ => return None,
    };
    let mut sum = 0;
    for (i, c) in base.chars().enumerate() {
        sum += c.to_digit(10)? * if i % 2 == 0 { 1 } else { 3 };
    }
    let full = format!("{base}{}", (10 - sum % 10) % 10);
    (digits.len() == 10 || digits == full).then_some(full)
}
pub fn edition(raw: &str) -> Option<String> {
    if let Some(n) = isbn(raw) {
        return Some(format!("isbn:{n}"));
    }
    let s = raw.trim().to_lowercase();
    let d = s
        .trim_start_matches("https://doi.org/")
        .trim_start_matches("doi:")
        .trim();
    let (prefix, code) = d.strip_prefix("10.")?.split_once('/')?;
    ((4..=9).contains(&prefix.len())
        && prefix.bytes().all(|x| x.is_ascii_digit())
        && !code.is_empty()
        && code.len() <= 240
        && !code.contains(['?', '#'])
        && !code.contains(char::is_whitespace))
    .then(|| format!("doi:{d}"))
}
pub fn work(raw: &str) -> Option<String> {
    let key = raw
        .trim()
        .trim_start_matches("https://openlibrary.org")
        .strip_prefix("/works/OL")?
        .strip_suffix('W')?;
    (!key.is_empty() && key.len() < 18 && key.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("ol:{key}"))
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub query: String,
    pub language: String,
    pub format: String,
    pub status: String,
    pub shelf: String,
    pub available: bool,
    pub stalled: bool,
    pub any: bool,
    pub author: String,
    pub series: String,
    pub favorite: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Search {
    pub filters: Filters,
    pub pages: bool,
    pub limit: usize,
}
#[derive(Serialize, Default)]
pub struct Hit {
    pub book: String,
    pub label: String,
    pub note: Option<String>,
    pub chapter: u32,
    pub page: Option<u32>,
}
#[derive(Serialize, Default)]
pub struct Matches {
    pub books: Vec<String>,
    pub total: usize,
    pub authors: Vec<String>,
    pub series: Vec<String>,
    pub notes: Vec<Hit>,
    pub words: Vec<Hit>,
    pub pages: Vec<Hit>,
}
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Saved {
    pub key: String,
    pub title: String,
    pub author: String,
    pub source: String,
    pub language: String,
    pub published: String,
    pub formats: Vec<String>,
    pub wanted: bool,
    pub pending: Option<String>,
    pub checked: String,
}
#[derive(Serialize, Default)]
pub struct LibraryOptions {
    pub rules: Vec<(String, Filters)>,
    pub series: Vec<(String, String, u32)>,
    pub excluded: Vec<String>,
    pub distinct: Vec<(String, String)>,
    pub saved: Vec<Saved>,
    pub hidden: bool,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Rule {
        name: String,
        filters: Option<Filters>,
    },
    Series {
        book: String,
        name: String,
        volume: u32,
    },
    Distinct {
        book: String,
        other: String,
    },
    Exclude {
        book: String,
    },
    Reset,
    Hide {
        hidden: bool,
    },
}
#[derive(Serialize, Default)]
pub struct Pick {
    pub book: String,
    pub reason: String,
    pub minutes: Option<(u32, u32)>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers() {
        assert_eq!(isbn("0-306-40615-2").as_deref(), Some("9780306406157"));
        assert_eq!(edition("urn:isbn:9780306406157"), edition("0306406152"));
        assert!(isbn("9780306406158").is_none());
        assert!(isbn("978あ6406157").is_none());
        assert_eq!(
            edition("https://doi.org/10.1234/ABC"),
            edition("doi:10.1234/abc")
        );
        assert!(work("https://other/works/OL2W").is_none());
    }
}
