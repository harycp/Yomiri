//! Canonical EPUB CFI 1.1 parser, serializer, range builder, and reading-order comparator.
//!
//! Designed for zero-IPC reading-order sorting of highlights, bookmarks, and locations in Rust,
//! supporting indirection (`!`), ranges (`parent,start,end`), ID assertions (`[id]`),
//! character offsets (`:n`), temporal (`~t`), spatial (`@x:y`), and text assertions (`[pre,post]`).

use std::cmp::Ordering;
use std::fmt;

use yomiri_models::{YomiriError, YomiriResult};
use serde::{Deserialize, Serialize};

/// Single structural step inside an EPUB CFI path (e.g. `/6[ch1]`, `/1:12[pre,post]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CfiStep {
    /// Step index: even = element child, odd = text-node chunk.
    pub index: u32,
    pub id_assertion: Option<String>,
    pub offset: Option<u32>,
    pub temporal: Option<f64>,
    pub spatial: Option<(f64, f64)>,
    pub text_assertion: Option<(String, String)>,
    pub side: Option<char>,
}

impl CfiStep {
    #[must_use]
    pub const fn element(index: u32) -> Self {
        Self {
            index,
            id_assertion: None,
            offset: None,
            temporal: None,
            spatial: None,
            text_assertion: None,
            side: None,
        }
    }

    #[must_use]
    pub const fn text(index: u32, offset: u32) -> Self {
        Self {
            index,
            id_assertion: None,
            offset: Some(offset),
            temporal: None,
            spatial: None,
            text_assertion: None,
            side: None,
        }
    }
}

/// Sequence of indirection-separated paths (`path1!path2!...`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CfiPath {
    pub segments: Vec<Vec<CfiStep>>,
}

impl CfiPath {
    /// Compares two point paths strictly in document reading order.
    #[must_use]
    pub fn cmp_order(&self, other: &Self) -> Ordering {
        let seg_len = self.segments.len().min(other.segments.len());
        for i in 0..seg_len {
            let ord = cmp_steps(&self.segments[i], &other.segments[i]);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        self.segments.len().cmp(&other.segments.len())
    }

    #[must_use]
    pub fn flatten_steps(&self) -> Vec<(usize, &CfiStep)> {
        let mut out = Vec::new();
        for (seg_idx, seg) in self.segments.iter().enumerate() {
            for step in seg {
                out.push((seg_idx, step));
            }
        }
        out
    }
}

/// Parsed EPUB CFI 1.1: either a single point or a range (`parent,start,end`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EpubCfi {
    Point(CfiPath),
    Range {
        parent: CfiPath,
        start: CfiPath,
        end: CfiPath,
    },
}

impl EpubCfi {
    /// Parses an `epubcfi(...)` string (or inner CFI body) into a structured `EpubCfi`.
    pub fn parse(raw: &str) -> YomiriResult<Self> {
        let trimmed = raw.trim();
        let inner = trimmed
            .strip_prefix("epubcfi(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(trimmed);

        if inner.is_empty() {
            return Err(YomiriError::ParseError("CFI kosong".to_string()));
        }

        let range_parts = split_unescaped_outside_brackets(inner, ',');
        match range_parts.len() {
            1 => Ok(Self::Point(parse_cfi_path(range_parts[0])?)),
            3 => Ok(Self::Range {
                parent: parse_cfi_path(range_parts[0])?,
                start: parse_cfi_path(range_parts[1])?,
                end: parse_cfi_path(range_parts[2])?,
            }),
            _ => Err(YomiriError::ParseError(format!(
                "Format range CFI tidak valid: {raw}"
            ))),
        }
    }

    /// Collapses this CFI to its start point path (for range) or returns the point path itself.
    #[must_use]
    pub fn start_point(&self) -> CfiPath {
        match self {
            Self::Point(p) => p.clone(),
            Self::Range { parent, start, .. } => concat_paths(parent, start),
        }
    }

    /// Collapses this CFI to its end point path (for range) or returns the point path itself.
    #[must_use]
    pub fn end_point(&self) -> CfiPath {
        match self {
            Self::Point(p) => p.clone(),
            Self::Range { parent, end, .. } => concat_paths(parent, end),
        }
    }

    /// Builds a canonical compact range CFI by factoring out the longest common prefix of two points.
    #[must_use]
    pub fn build_range(start: &CfiPath, end: &CfiPath) -> Self {
        let mut parent_segs: Vec<Vec<CfiStep>> = Vec::new();
        let mut start_rem: Vec<Vec<CfiStep>> = Vec::new();
        let mut end_rem: Vec<Vec<CfiStep>> = Vec::new();

        let min_segs = start.segments.len().min(end.segments.len());
        let mut diverged = false;

        for s_idx in 0..min_segs {
            let a = &start.segments[s_idx];
            let b = &end.segments[s_idx];
            if diverged {
                start_rem.push(a.clone());
                end_rem.push(b.clone());
                continue;
            }
            let mut common = 0;
            while common < a.len() && common < b.len() && a[common] == b[common] {
                common += 1;
            }
            if common == a.len() && common == b.len() {
                parent_segs.push(a.clone());
            } else {
                if common > 0 {
                    parent_segs.push(a[..common].to_vec());
                }
                start_rem.push(a[common..].to_vec());
                end_rem.push(b[common..].to_vec());
                diverged = true;
            }
        }

        if start.segments.len() > min_segs {
            start_rem.extend(start.segments[min_segs..].iter().cloned());
        }
        if end.segments.len() > min_segs {
            end_rem.extend(end.segments[min_segs..].iter().cloned());
        }

        if parent_segs.is_empty() {
            return Self::Point(start.clone());
        }

        Self::Range {
            parent: CfiPath {
                segments: parent_segs,
            },
            start: CfiPath {
                segments: start_rem,
            },
            end: CfiPath { segments: end_rem },
        }
    }

    /// Compares two CFIs in strict document reading order (start point, then end point).
    #[must_use]
    pub fn cmp_order(&self, other: &Self) -> Ordering {
        let ord = self.start_point().cmp_order(&other.start_point());
        if ord != Ordering::Equal {
            return ord;
        }
        self.end_point().cmp_order(&other.end_point())
    }
}

impl Eq for EpubCfi {}

impl PartialOrd for EpubCfi {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EpubCfi {
    fn cmp(&self, other: &Self) -> Ordering {
        self.cmp_order(other)
    }
}

impl fmt::Display for EpubCfi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Point(p) => write!(f, "epubcfi({})", format_path(p)),
            Self::Range { parent, start, end } => write!(
                f,
                "epubcfi({},{},{})",
                format_path(parent),
                format_path(start),
                format_path(end)
            ),
        }
    }
}

/// Convenience reading-order comparator for optional CFI strings (gracefully falls back to lexicographic).
#[must_use]
pub fn compare_cfi_strings(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (
        a.and_then(|s| EpubCfi::parse(s).ok()),
        b.and_then(|s| EpubCfi::parse(s).ok()),
    ) {
        (Some(ca), Some(cb)) => ca.cmp(&cb),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(&b),
    }
}

fn concat_paths(parent: &CfiPath, suffix: &CfiPath) -> CfiPath {
    if parent.segments.is_empty() {
        return suffix.clone();
    }
    if suffix.segments.is_empty() {
        return parent.clone();
    }
    let mut segments = parent.segments.clone();
    if let Some(first_suf) = suffix.segments.first()
        && let Some(last_par) = segments.last_mut()
    {
        last_par.extend(first_suf.iter().cloned());
    }
    for seg in suffix.segments.iter().skip(1) {
        segments.push(seg.clone());
    }
    CfiPath { segments }
}

fn cmp_steps(a: &[CfiStep], b: &[CfiStep]) -> Ordering {
    let min_len = a.len().min(b.len());
    for i in 0..min_len {
        let sa = &a[i];
        let sb = &b[i];
        let ord = sa.index.cmp(&sb.index);
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = sa.offset.unwrap_or(0).cmp(&sb.offset.unwrap_or(0));
        if ord != Ordering::Equal {
            return ord;
        }
        if let (Some(ta), Some(tb)) = (sa.temporal, sb.temporal)
            && let Some(o) = ta.partial_cmp(&tb)
            && o != Ordering::Equal
        {
            return o;
        }
        if let (Some((ax, ay)), Some((bx, by))) = (sa.spatial, sb.spatial) {
            if let Some(o) = ay.partial_cmp(&by)
                && o != Ordering::Equal
            {
                return o;
            }
            if let Some(o) = ax.partial_cmp(&bx)
                && o != Ordering::Equal
            {
                return o;
            }
        }
    }
    a.len().cmp(&b.len())
}

fn parse_cfi_path(raw: &str) -> YomiriResult<CfiPath> {
    let seg_strs = split_unescaped_outside_brackets(raw, '!');
    let mut segments = Vec::with_capacity(seg_strs.len());
    for seg_str in seg_strs {
        segments.push(parse_cfi_segment(seg_str)?);
    }
    Ok(CfiPath { segments })
}

fn parse_cfi_segment(raw: &str) -> YomiriResult<Vec<CfiStep>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let step_tokens = split_unescaped_outside_brackets(trimmed, '/');
    let mut steps = Vec::new();

    for tok in step_tokens {
        if tok.is_empty() {
            continue;
        }
        steps.push(parse_cfi_step(tok)?);
    }
    Ok(steps)
}

fn parse_cfi_step(token: &str) -> YomiriResult<CfiStep> {
    let bytes = token.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    if pos == 0 {
        return Err(YomiriError::ParseError(format!(
            "Step CFI tidak diawali angka: {token}"
        )));
    }
    let index: u32 = token[..pos]
        .parse()
        .map_err(|_| YomiriError::ParseError(format!("Index CFI tidak valid: {token}")))?;

    let mut step = CfiStep::element(index);
    let rest = &token[pos..];
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        match chars[i] {
            ':' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let num: String = chars[start..i].iter().collect();
                step.offset = Some(num.parse().map_err(|_| {
                    YomiriError::ParseError(format!("Offset CFI tidak valid: {token}"))
                })?);
            }
            '~' => {
                i += 1;
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let num: String = chars[start..i].iter().collect();
                step.temporal = num.parse().ok();
            }
            '@' => {
                i += 1;
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ':')
                {
                    i += 1;
                }
                let pair: String = chars[start..i].iter().collect();
                if let Some((xs, ys)) = pair.split_once(':')
                    && let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>())
                {
                    step.spatial = Some((x, y));
                }
            }
            '[' => {
                i += 1;
                let mut buf = String::new();
                while i < chars.len() {
                    if chars[i] == '^' && i + 1 < chars.len() {
                        buf.push('^');
                        buf.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    if chars[i] == ']' {
                        i += 1;
                        break;
                    }
                    buf.push(chars[i]);
                    i += 1;
                }
                parse_assertion_into_step(&buf, &mut step);
            }
            _ => {
                i += 1;
            }
        }
    }

    Ok(step)
}

fn parse_assertion_into_step(raw: &str, step: &mut CfiStep) {
    // Strip trailing `;s=a` / `;s=b` parameter if present
    let (body, param) = match split_once_unescaped(raw, ';') {
        Some((b, p)) => (b, Some(p)),
        None => (raw, None),
    };

    if let Some(p) = param
        && let Some(side_str) = p.strip_prefix("s=")
    {
        step.side = side_str.chars().next();
    }

    if let Some((pre, post)) = split_once_unescaped(body, ',') {
        step.text_assertion = Some((unescape_cfi(pre), unescape_cfi(post)));
    } else if !body.is_empty() {
        step.id_assertion = Some(unescape_cfi(body));
    }
}

fn split_unescaped_outside_brackets(input: &str, delim: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut escaped = false;
    let mut start = 0usize;

    for (idx, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '^' {
            escaped = true;
            continue;
        }
        match ch {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            c if c == delim && depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn split_once_unescaped(input: &str, delim: char) -> Option<(&str, &str)> {
    let mut escaped = false;
    for (idx, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '^' {
            escaped = true;
            continue;
        }
        if ch == delim {
            return Some((&input[..idx], &input[idx + ch.len_utf8()..]));
        }
    }
    None
}

fn escape_cfi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '^' | '[' | ']' | '(' | ')' | ',' | ';' | '=') {
            out.push('^');
        }
        out.push(ch);
    }
    out
}

fn unescape_cfi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '^'
            && let Some(next) = chars.next()
        {
            out.push(next);
            continue;
        }
        out.push(ch);
    }
    out
}

fn format_path(path: &CfiPath) -> String {
    path.segments
        .iter()
        .map(|seg| {
            let mut s = String::new();
            for step in seg {
                s.push('/');
                s.push_str(&step.index.to_string());
                if let Some(offset) = step.offset {
                    s.push(':');
                    s.push_str(&offset.to_string());
                }
                if let Some(t) = step.temporal {
                    s.push('~');
                    s.push_str(&t.to_string());
                }
                if let Some((x, y)) = step.spatial {
                    s.push('@');
                    s.push_str(&format!("{x}:{y}"));
                }
                if let Some(ref id) = step.id_assertion {
                    s.push('[');
                    s.push_str(&escape_cfi(id));
                    if let Some(side) = step.side {
                        s.push_str(&format!(";s={side}"));
                    }
                    s.push(']');
                } else if let Some((ref pre, ref post)) = step.text_assertion {
                    s.push('[');
                    s.push_str(&escape_cfi(pre));
                    s.push(',');
                    s.push_str(&escape_cfi(post));
                    if let Some(side) = step.side {
                        s.push_str(&format!(";s={side}"));
                    }
                    s.push(']');
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("!")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips_point_and_range_cfis() {
        let point = EpubCfi::parse("epubcfi(/6/8[ch02]!/4/2/1:14[hello^,world,next])").unwrap();
        assert_eq!(
            point.to_string(),
            "epubcfi(/6/8[ch02]!/4/2/1:14[hello^,world,next])"
        );

        let range = EpubCfi::parse("epubcfi(/6/4!/4/2,/1:5,/1:28)").unwrap();
        assert_eq!(range.to_string(), "epubcfi(/6/4!/4/2,/1:5,/1:28)");
        assert_eq!(range.start_point().to_string_for_test(), "/6/4!/4/2/1:5");
        assert_eq!(range.end_point().to_string_for_test(), "/6/4!/4/2/1:28");
    }

    #[test]
    fn orders_cfis_in_true_reading_order() {
        let mut cfis = vec![
            EpubCfi::parse("epubcfi(/6/12!/4/2/1:0)").unwrap(),
            EpubCfi::parse("epubcfi(/6/4!/4/10/1:20)").unwrap(),
            EpubCfi::parse("epubcfi(/6/4!/4/2,/1:10,/1:40)").unwrap(),
            EpubCfi::parse("epubcfi(/6/4!/4/2,/1:10,/1:15)").unwrap(),
            EpubCfi::parse("epubcfi(/6/4!/4/2/1:3)").unwrap(),
        ];
        cfis.sort();
        let rendered: Vec<String> = cfis.into_iter().map(|c| c.to_string()).collect();
        assert_eq!(
            rendered,
            vec![
                "epubcfi(/6/4!/4/2/1:3)",
                "epubcfi(/6/4!/4/2,/1:10,/1:15)",
                "epubcfi(/6/4!/4/2,/1:10,/1:40)",
                "epubcfi(/6/4!/4/10/1:20)",
                "epubcfi(/6/12!/4/2/1:0)",
            ]
        );
    }

    #[test]
    fn builds_compact_range_with_common_prefix() {
        let a = EpubCfi::parse("epubcfi(/6/6!/4/2/1:4)").unwrap();
        let b = EpubCfi::parse("epubcfi(/6/6!/4/2/1:22)").unwrap();
        let range = EpubCfi::build_range(&a.start_point(), &b.end_point());
        assert_eq!(range.to_string(), "epubcfi(/6/6!/4/2,/1:4,/1:22)");
    }

    impl CfiPath {
        fn to_string_for_test(&self) -> String {
            format_path(self)
        }
    }
}
