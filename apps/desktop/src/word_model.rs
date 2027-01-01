//! Optional, local-only word vectors in text word2vec format. Data is not
//! executable. Verify the reader-supplied digest before installing or opening.
use super::{AppState, dialog_text, pick_file_async};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use tauri::{AppHandle, State};
use tauri_plugin_fs::{FsExt, OpenOptions};
use tokio::sync::Semaphore;
use yomiri_formats::study::{MAX_RELATED, MatchMode, Matcher, is_related_term};

// Include validation and the SQLite write in the same bounded operation.
static MODEL_WORK: Semaphore = Semaphore::const_new(1);

const LIMIT: usize = 16 * 1024 * 1024;
const INVALID: &str = "Periksa paket dan sidik berkas";

fn validate(data: &[u8], expected: &str) -> Result<(), String> {
    if data.len() > LIMIT
        || !format!("{:x}", Sha256::digest(data)).eq_ignore_ascii_case(expected.trim())
    {
        return Err(INVALID.into());
    }
    Ok(())
}
fn visit(data: &str, mut cb: impl FnMut(&str, &[f32])) -> Result<(), String> {
    let mut lines = data.trim_start_matches('\u{feff}').lines();
    let mut header = lines.next().ok_or(INVALID)?.split_whitespace();
    let n: usize = header.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
    let d: usize = header.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
    if !(2..=100_000).contains(&n) || !(2..=512).contains(&d) || header.next().is_some() {
        return Err(INVALID.into());
    }
    let mut vector = Vec::with_capacity(d);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..n {
        let mut row = lines.next().ok_or(INVALID)?.split_whitespace();
        let word = row.next().ok_or(INVALID)?;
        if word.len() > 120 || word.chars().any(char::is_control) || !seen.insert(word) {
            return Err(INVALID.into());
        }
        vector.clear();
        for _ in 0..d {
            let value: f32 = row.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
            if !value.is_finite() {
                return Err(INVALID.into());
            }
            vector.push(value);
        }
        if row.next().is_some() {
            return Err(INVALID.into());
        }
        let norm = vector
            .iter()
            .map(|x| f64::from(*x).powi(2))
            .sum::<f64>()
            .sqrt();
        if norm.is_finite() && norm > 0.0 {
            for x in &mut vector {
                *x = (f64::from(*x) / norm) as f32
            }
            cb(word, &vector);
        } else {
            return Err(INVALID.into());
        }
    }
    if lines.any(|s| !s.trim().is_empty()) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn related(data: &str, query: &str) -> Result<Vec<String>, String> {
    let matcher = Matcher::new(query, MatchMode::Related);
    let terms = matcher.keys();
    let mut vectors = std::collections::BTreeMap::new();
    visit(data, |word, v| {
        let key = word.to_lowercase();
        if terms.contains(&key) && (word == key || !vectors.contains_key(&key)) {
            vectors.insert(key, v.to_vec());
        }
    })?;
    if vectors.is_empty() {
        return Ok(vec![]);
    }
    let mut best = Vec::<(String, f64)>::new();
    visit(data, |word, v| {
        let key = word.to_lowercase();
        if terms.contains(&key) || !is_related_term(&key) {
            return;
        }
        let score = vectors
            .values()
            .map(|t| {
                t.iter()
                    .zip(v)
                    .map(|(x, y)| f64::from(*x) * f64::from(*y))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        if score < 0.68 || (best.len() == MAX_RELATED && best[MAX_RELATED - 1].1 > score) {
            return;
        }
        if let Some((_, current)) = best.iter_mut().find(|(w, _)| *w == key) {
            if *current >= score {
                return;
            }
            *current = score;
        } else {
            best.push((key, score));
        }
        best.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        best.truncate(MAX_RELATED);
    })?;
    Ok(best.into_iter().map(|(w, _)| w).collect())
}

#[derive(Serialize, Default)]
pub struct ModelInfo {
    bytes: i64,
    terms: Vec<String>,
    cancelled: bool,
}

#[tauri::command]
pub async fn study_model(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
    digest: String,
    query: String,
) -> Result<ModelInfo, String> {
    let storage = state.storage.clone();
    if query.len() > 1024 || digest.len() > 128 {
        return Err(INVALID.into());
    }
    let file = if action == "install" {
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(INVALID.into());
        }
        pick_file_async(
            &app,
            dialog_text(
                &app,
                ("Pilih model kata", "Vektor kata"),
                ("Choose word model", "Word vectors"),
            ),
            &["vec", "txt"],
        )
        .await
    } else {
        None
    };
    let cancelled = action == "install" && file.is_none();
    let permit = if action == "status" || cancelled {
        None
    } else {
        Some(MODEL_WORK.acquire().await.map_err(|_| INVALID)?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let mut info = ModelInfo {
            cancelled,
            ..Default::default()
        };
        match action.as_str() {
            "remove" => storage.set_word_model(None).map_err(|_| INVALID)?,
            "install" => {
                if let Some(file) = file {
                    let mut data = Vec::new();
                    app.fs()
                        .open(file, OpenOptions::new().read(true).clone())
                        .map_err(|_| INVALID)?
                        .take((LIMIT + 1) as u64)
                        .read_to_end(&mut data)
                        .map_err(|_| INVALID)?;
                    validate(&data, &digest)?;
                    visit(std::str::from_utf8(&data).map_err(|_| INVALID)?, |_, _| {})?;
                    storage
                        .set_word_model(Some((&digest, &data)))
                        .map_err(|_| INVALID)?;
                }
            }
            "expand" => {
                if let Some((hash, data)) = storage.word_model().map_err(|_| INVALID)? {
                    validate(&data, &hash)?;
                    info.terms = related(std::str::from_utf8(&data).map_err(|_| INVALID)?, &query)?;
                }
            }
            "status" => {}
            _ => return Err(INVALID.to_owned()),
        }
        info.bytes = storage.word_model_size().map_err(|_| INVALID)?;
        Ok(info)
    })
    .await
    .map_err(|_| INVALID)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_before_accepting_and_matches_by_cosine() {
        let data = "3 2\nlaut 1 0\nsamudra 0.9 0.1\npasir 0 1";
        assert_eq!(related(data, "laut").unwrap(), ["samudra"]);
        assert!(validate(data.as_bytes(), "00").is_err());
        validate(
            data.as_bytes(),
            &format!("{:x}", Sha256::digest(data.as_bytes())),
        )
        .unwrap();
        assert!(related("2 2\nlaut NaN 1\nudara 1 0", "laut").is_err());
        assert!(related("99999999 99999999\n", "test").is_err());
    }

    #[test]
    fn model_limits_and_unicode_are_deterministic() {
        let data = "\u{feff}7 2\r\nLAUT 1e30 0\r\nSamudra 1e-30 0\r\nsamudra 1 0\nYang 1 0\nisi_air 1 0\nombak 1 0\nDarat 0.67 0.75";
        assert_eq!(related(data, "Laut").unwrap(), ["ombak", "samudra"]);
        assert!(related(data, "dunia").unwrap().is_empty());
        for invalid in [
            "2 2\nair 0 0\nbatu 1 1",
            "2 2\nair 1 0\nair 1 1",
            "2 2\nair 1 1",
            "2 2\nair 1 0\nbatu 1 1\nsisa",
            "2 513",
            "2 2\nair 0 inf\nbatu 1 0",
        ] {
            assert!(related(invalid, "air").is_err());
        }
        let mut many = String::from("13 2\nlaut 1 0");
        for i in (0..12).rev() {
            many.push_str(&format!("\nkata{i:02} 1 0"));
        }
        assert_eq!(
            related(&many, "laut").unwrap(),
            [
                "kata00", "kata01", "kata02", "kata03", "kata04", "kata05", "kata06", "kata07"
            ]
        );
    }
}
