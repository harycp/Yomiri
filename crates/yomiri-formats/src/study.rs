//! Unicode-aware passage matching and extractive reading aids. Every result
//! is a slice of its source. No book or filesystem access takes place here.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MatchMode {
    Phrase,
    Keywords,
    Fuzzy,
    Related,
}

#[derive(Serialize, Debug)]
pub struct Passage {
    pub section_index: u32,
    pub source: &'static str,
    pub note_id: Option<String>,
    pub snippet: String,
    pub match_text: String,
    pub occurrence_in_section: u32,
    pub score: u32,
}

#[derive(Serialize, Default)]
pub struct Batch {
    pub hits: Vec<Passage>,
    pub counts: BTreeMap<u32, u32>,
    pub skipped: u32,
    pub next: u32,
}

pub fn normalize(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for part in text.split_whitespace() {
        if !output.is_empty() {
            output.push(' ')
        }
        output.push_str(part);
    }
    output
}

fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.match_indices(char::is_alphanumeric)
        .filter_map(move |(offset, _)| {
            if offset != 0 && text[..offset].chars().next_back()?.is_alphanumeric() {
                return None;
            }
            let word = text[offset..]
                .split(|c: char| !c.is_alphanumeric())
                .next()?;
            Some((offset, word))
        })
}

fn important(s: &str) -> bool {
    const STOP: &str = "a an the of to when why how what where who explain this these those was were is are as or it in at and his her for from they she you with will not but have had has that about their which one all been your into our its can would there than dari adalah atau dan yang oleh dengan juga ini itu ada pada dalam untuk tidak kita kami anda saya kamu seperti bisa akan namun lebih mereka sebagai telah suatu satu sebuah karena maka ketika dapat ia dia apa siapa bagaimana mengapa kenapa jelaskan kapan mana tentang sangat agar jadi sudah begitu setiap saat masih bahwa hanya lagi tersebut";
    s.len() >= 3
        && s.len() <= 80
        && !s.chars().all(char::is_numeric)
        && !STOP.split_ascii_whitespace().any(|w| w == s)
}

// A single insertion, deletion, substitution or adjacent transposition. Very
// short words require an exact match to avoid returning most of a page.
fn near(term: &str, word: &str) -> bool {
    if term == word {
        return true;
    }
    if term.chars().count() < 4 || term.len().abs_diff(word.len()) > 4 {
        return false;
    }
    let mut a = term.chars();
    let mut b = word.chars();
    loop {
        let (x, y) = (a.next(), b.next());
        if x == y {
            if x.is_none() {
                return true;
            }
            continue;
        }
        if a.as_str() == b.as_str() {
            return true;
        }
        if x.is_some()
            && x == b.clone().next()
            && a.clone().next() == y
            && a.clone().skip(1).eq(b.clone().skip(1))
        {
            return true;
        }
        return (x.is_some()
            && std::iter::once(x.unwrap_or_default())
                .chain(a.clone())
                .eq(b.clone()))
            || (y.is_some() && std::iter::once(y.unwrap_or_default()).chain(b).eq(a));
    }
}

const SENTENCE_END: [char; 7] = ['.', '?', '!', '。', '！', '？', '\n'];
pub const MAX_RELATED: usize = 8;

pub fn is_related_term(term: &str) -> bool {
    important(term) && term.chars().all(char::is_alphanumeric)
}

pub struct Matcher {
    mode: MatchMode,
    needle: String,
    keys: Vec<String>,
    expanded: HashSet<String>,
}
impl Matcher {
    pub fn new(query: &str, mode: MatchMode) -> Self {
        let needle = normalize(query).to_lowercase();
        let mut keys = Vec::new();
        for (_, s) in words(&needle) {
            if mode == MatchMode::Related && !important(s) {
                continue;
            }
            if !keys.iter().any(|k| k == s) {
                keys.push(s.to_owned())
            }
            if keys.len() == 16 {
                break;
            }
        }
        Self {
            mode,
            needle,
            keys,
            expanded: HashSet::new(),
        }
    }
    pub fn keys(&self) -> &[String] {
        &self.keys
    }
    pub fn expand(&mut self, values: impl IntoIterator<Item = String>) {
        if self.mode != MatchMode::Related {
            return;
        }
        for term in values {
            if self.expanded.len() >= MAX_RELATED {
                break;
            }
            let term = term.to_lowercase();
            if is_related_term(&term) && !self.keys.contains(&term) {
                self.expanded.insert(term);
            }
        }
    }
    pub fn phrase(&self) -> Option<&str> {
        (self.mode == MatchMode::Phrase && self.needle.is_ascii() && self.needle.len() >= 3)
            .then_some(&self.needle)
    }
    pub fn scan(
        &self,
        out: &mut Batch,
        chapter: u32,
        source: &'static str,
        note: Option<&str>,
        text: &str,
    ) {
        if self.needle.is_empty() || text.is_empty() {
            return;
        }
        let lower = text.to_lowercase();
        // Case folding may change byte offsets (e.g. capital dotted I).
        let mut offsets = Vec::new();
        if lower.len() != text.len()
            || text
                .chars()
                .any(|ch| ch.to_lowercase().map(char::len_utf8).sum::<usize>() != ch.len_utf8())
        {
            for (i, c) in text.char_indices() {
                for folded in c.to_lowercase() {
                    offsets.extend(std::iter::repeat_n(i, folded.len_utf8()));
                }
            }
            offsets.push(text.len());
        }
        let original = |offset: usize| offsets.get(offset).copied().unwrap_or(offset);
        let mut occurrences: HashMap<&str, (usize, u32)> = HashMap::new();
        let mut emit = |start: usize, end: usize, score: u32| {
            let a = original(start);
            let b = original(end);
            if b <= a || b > text.len() {
                return;
            }
            if self.mode != MatchMode::Related {
                *out.counts.entry(chapter).or_default() += 1;
            }
            if out.hits.len() >= 160 && self.mode != MatchMode::Related {
                return;
            }
            let matched = &text[a..b];
            // DOM navigation counts literal occurrences, including ones outside a keyword window.
            let key = &lower[start..end];
            let (cursor, occurrence) = occurrences.entry(key).or_default();
            if start > *cursor {
                *occurrence += lower[*cursor..start].matches(key).count() as u32;
            }
            *cursor = end;
            let from = text[..a].char_indices().rev().nth(66).map_or(0, |(i, _)| i);
            let to = text[b..]
                .char_indices()
                .nth(94)
                .map_or(text.len(), |(i, _)| b + i);
            let snippet = if self.mode == MatchMode::Related {
                let left = text[from..a].rfind(SENTENCE_END).map_or(from, |i| {
                    from + i + text[from + i..].chars().next().map_or(0, char::len_utf8)
                });
                let right = text[b..to].find(SENTENCE_END).map_or(to, |i| {
                    b + i + text[b + i..].chars().next().map_or(0, char::len_utf8)
                });
                text[left..right].trim().to_owned()
            } else {
                text[from..to].to_owned()
            };
            let index = *occurrence;
            *occurrence += 1;
            // Prefer digital text when both layers contain the same evidence.
            if self.mode == MatchMode::Related
                && out.hits.iter().any(|hit| {
                    hit.section_index == chapter && hit.snippet == snippet && hit.score >= score
                })
            {
                return;
            }
            if self.mode == MatchMode::Related {
                *out.counts.entry(chapter).or_default() += 1;
            }
            out.hits.push(Passage {
                section_index: chapter,
                source,
                note_id: note.map(str::to_owned),
                snippet,
                match_text: matched.into(),
                occurrence_in_section: index,
                score,
            });
            if self.mode == MatchMode::Related && out.hits.len() >= 80 {
                out.hits.sort_by_key(|p| std::cmp::Reverse(p.score));
                out.hits.truncate(40);
            }
        };
        match self.mode {
            MatchMode::Phrase => {
                for (at, m) in lower.match_indices(&self.needle) {
                    emit(at, at + m.len(), 1)
                }
            }
            MatchMode::Fuzzy => {
                for (at, m) in words(&lower) {
                    if near(&self.needle, m) {
                        emit(at, at + m.len(), 1)
                    }
                }
            }
            MatchMode::Keywords => {
                let mut recent = vec![None; self.keys.len()];
                for (at, word) in words(&lower) {
                    if let Some(key) = self.keys.iter().position(|k| k == word) {
                        recent[key] = Some(at);
                        if recent.iter().all(|p| p.is_some_and(|i| at - i <= 200)) {
                            emit(at, at + word.len(), 1);
                            recent.fill(None)
                        }
                    }
                }
            }
            MatchMode::Related => self.related(&lower, emit),
        }
    }

    // One anchor per sentence. Score only the nearby distinct terms visible
    // in its excerpt. A model-only suggestion never outranks a direct match.
    fn related(&self, text: &str, mut emit: impl FnMut(usize, usize, u32)) {
        if self.keys.is_empty() {
            return;
        }
        let mut offset = 0;
        for sentence in text.split_inclusive(SENTENCE_END) {
            let mut recent = [None; 16];
            let mut expansion = None;
            let mut best = (0, 0, 0);
            for (at, word) in words(sentence) {
                let end = at + word.len();
                let Some(key) = self.keys.iter().position(|k| k == word) else {
                    if self.expanded.contains(word) {
                        expansion = Some(at);
                        if best.2 == 0 {
                            best = (at, end, 1);
                        }
                    }
                    continue;
                };
                recent[key] = Some(at);
                let nearby = |pos: &usize| at - *pos <= 66;
                let coverage = recent.iter().flatten().copied().filter(nearby).count() as u32;
                let exact = sentence[..end]
                    .strip_suffix(&self.needle)
                    .is_some_and(|before| {
                        before
                            .chars()
                            .next_back()
                            .is_none_or(|c| !c.is_alphanumeric())
                    });
                let score = coverage * 10
                    + u32::from(exact) * 4
                    + u32::from(expansion.as_ref().is_some_and(nearby));
                if score > best.2 {
                    best = (at, end, score);
                }
            }
            if best.2 > 0 {
                emit(offset + best.0, offset + best.1, best.2);
            }
            offset += sentence.len();
        }
    }
}

#[derive(Serialize)]
pub struct Citation {
    pub text: String,
    pub occurrence_in_section: u32,
}

#[derive(Serialize, Default)]
pub struct Recap {
    pub terms: Vec<String>,
    pub sentences: Vec<Citation>,
    pub previous: Option<Citation>,
    pub words: usize,
}

const REVIEW_BYTES: usize = 16_000;
const EXCERPT_CHARS: usize = 420;

pub fn recap(text: &str) -> Recap {
    let start = text.ceil_char_boundary(text.len().saturating_sub(REVIEW_BYTES));
    let mut tail = &text[start..];
    if start != 0 && text[..start].ends_with(char::is_alphanumeric) {
        // Do not teach a word fragment created by the byte limit.
        tail = tail.trim_start_matches(char::is_alphanumeric);
    }
    let mut counts = BTreeMap::<String, usize>::new();
    let mut total = 0;
    for (_, word) in words(tail) {
        total += 1;
        let key = word.to_lowercase();
        if important(&key) {
            *counts.entry(key).or_default() += 1
        }
    }
    let mut terms: Vec<_> = counts.into_iter().collect();
    terms.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let terms: Vec<_> = terms.into_iter().take(6).map(|(k, _)| k).collect();

    let mut offset = text.len() - tail.len();
    let mut previous = None;
    let mut ranked = Vec::new();
    for part in tail.split_inclusive(SENTENCE_END) {
        offset += part.len();
        let trimmed = part.trim_end();
        let start = trimmed
            .char_indices()
            .rev()
            .nth(EXCERPT_CHARS - 1)
            .map_or(0, |(i, _)| i);
        let excerpt = trimmed[start..].trim_start();
        if excerpt.chars().take(4).count() < 4 || !excerpt.chars().any(char::is_alphanumeric) {
            continue;
        }
        let position = offset - (part.len() - trimmed.len()) - excerpt.len();
        previous = Some((position, excerpt));
        let score = words(excerpt)
            .map(|(_, w)| w.to_lowercase())
            .filter(|w| terms.contains(w))
            .collect::<HashSet<_>>()
            .len();
        ranked.push((
            std::cmp::Reverse(score),
            std::cmp::Reverse(position),
            excerpt,
        ));
    }
    ranked.sort_unstable();
    let mut chosen = Vec::new();
    let mut seen = HashSet::new();
    for (_, std::cmp::Reverse(position), excerpt) in ranked {
        if seen.insert(normalize(excerpt).to_lowercase()) {
            chosen.push((position, excerpt));
            if chosen.len() == 3 {
                break;
            }
        }
    }
    chosen.sort_unstable();
    // Only occurrence counting sees the earlier prefix. Ranking, terms and
    // returned text stay within the final bounded window.
    let cite = |(position, excerpt): (usize, &str)| {
        let needle = normalize(excerpt).to_lowercase();
        Citation {
            text: excerpt.to_owned(),
            occurrence_in_section: normalize(&text[..position])
                .to_lowercase()
                .matches(&needle)
                .count() as u32,
        }
    };
    Recap {
        terms,
        sentences: chosen.into_iter().map(cite).collect(),
        previous: previous.map(cite),
        words: total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(mode: MatchMode, q: &str, s: &str) -> Batch {
        let mut b = Batch::default();
        Matcher::new(q, mode).scan(&mut b, 2, "text", None, s);
        b
    }
    #[test]
    fn literal_and_approximate_matches_preserve_source() {
        let b = find(MatchMode::Phrase, "ARTHUR", "İstanbul, Arthur and ARTHUR");
        assert_eq!(b.counts[&2], 2);
        assert_eq!(b.hits[0].match_text, "Arthur");
        assert_eq!(b.hits[1].occurrence_in_section, 1);
        assert_eq!(find(MatchMode::Phrase, "海", "海と海").counts[&2], 2);
        assert_eq!(
            find(
                MatchMode::Fuzzy,
                "arthur",
                "arthur arthurx arthr arh tur atrhur artbur other"
            )
            .counts[&2],
            5
        );
        assert!(find(MatchMode::Fuzzy, "air", "sir").hits.is_empty());
        assert_eq!(
            find(MatchMode::Keywords, "air laut", "laut dan air. air tawar.").counts[&2],
            1
        );
        assert!(
            find(MatchMode::Keywords, "air laut", "air tawar")
                .hits
                .is_empty()
        );
        assert_eq!(
            find(MatchMode::Phrase, "air", &"air ".repeat(256)).counts[&2],
            256
        );
    }
    #[test]
    fn navigation_skips_earlier_isolated_occurrences() {
        let text = format!("laut {}air laut", "x ".repeat(108));
        let batch = find(MatchMode::Keywords, "air laut", &text);
        assert_eq!(batch.hits[0].occurrence_in_section, 1);
    }
    #[test]
    fn recaps_and_references_are_extractive() {
        let text = "Arthur menemukan buku laut. Buku itu berisi peta. Arthur membaca peta.";
        let summary = recap(text);
        assert!(summary.sentences.iter().all(|s| text.contains(&s.text)));
        assert!(summary.terms.contains(&"arthur".to_string()));
        assert!(
            find(MatchMode::Related, "Where is the castle?", text)
                .hits
                .is_empty()
        );
        assert!(
            !find(MatchMode::Related, "Siapa Arthur?", text)
                .hits
                .is_empty()
        );
    }

    #[test]
    fn related_prefers_coverage_and_separates_sentences_and_layers() {
        let mut matcher = Matcher::new("air laut", MatchMode::Related);
        matcher.expand(["SAMUDRA", "yang", "air", "laut", "bad term"].map(String::from));
        let mut b = Batch::default();
        let text = "Cair dan samudra. Laut! Air air air？Air laut. Samudra luas.";
        matcher.scan(&mut b, 1, "text", None, text);
        matcher.scan(
            &mut b,
            1,
            "ocr",
            None,
            "Air laut. Lapisan air laut lainnya.",
        );
        assert_eq!(b.hits.len(), 6);
        assert_eq!(b.counts[&1], 6);
        let best = b.hits.iter().max_by_key(|h| h.score).unwrap();
        assert_eq!(best.source, "ocr");
        assert_eq!(b.hits[3].occurrence_in_section, 1);
        assert_eq!(b.hits[3].snippet, "Air laut.");
        assert!(b.hits[3].score > b.hits[2].score && b.hits[2].score > b.hits[0].score);
        assert_eq!(b.hits[2].occurrence_in_section, 1);
        assert_eq!(b.hits[2].score, b.hits[1].score);
        assert_eq!(b.hits[4].snippet, "Samudra luas.");
    }
    #[test]
    fn later_direct_evidence_survives_frequent_terms() {
        let mut text = String::new();
        for i in 0..500 {
            text.push_str(&format!("Laut {i}. "));
        }
        text.push_str("Air laut.");
        let b = find(MatchMode::Related, "air laut", &text);
        assert!(b.hits.len() < 80);
        let best = b.hits.iter().max_by_key(|h| h.score).unwrap();
        assert_eq!(best.occurrence_in_section, 500);
        assert_eq!(best.snippet, "Air laut.");
    }
    #[test]
    fn recap_keeps_last_literal_location_and_strict_unicode_window() {
        let text = format!(
            "Rahasia. AIR  LAUT. {}. Air laut. Air laut.",
            "海 ".repeat(5000)
        );
        let r = recap(&text);
        assert!(!r.terms.iter().any(|t| t == "rahasia"));
        assert_eq!(
            r.sentences.iter().filter(|s| s.text == "Air laut.").count(),
            1
        );
        assert_eq!(r.previous.unwrap().occurrence_in_section, 2);
        assert_eq!(r.sentences.last().unwrap().occurrence_in_section, 2);
        let long = format!("{} penutup.", "kata ".repeat(300));
        let r = recap(&long);
        let last = r.previous.unwrap();
        assert!(last.text.ends_with("penutup.") && last.text.chars().count() <= 420);
        assert!(recap("   ...!").previous.is_none());
    }
}
