//! Local AnkiConnect JSON-RPC v6 client (`http://127.0.0.1:8765`) for sending
//! book notes/highlights and saved vocabulary words directly into local Anki decks.

use std::time::Duration;

use haread_models::{AnkiExportReport, HareadError, HareadResult, Note, VocabWord};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MODEL_NOTE: &str = "haread Note";
const MODEL_VOCAB: &str = "haread Vocab";

#[derive(Debug, Serialize)]
struct AnkiRequest<'a> {
    action: &'a str,
    version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct AnkiResponse {
    result: Value,
    error: Option<String>,
}

fn build_client() -> HareadResult<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| HareadError::ServiceError(e.to_string()))
}

fn validate_anki_url(raw: &str) -> HareadResult<String> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| HareadError::ValidationError("Alamat Anki tidak valid.".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(HareadError::ValidationError(
            "Alamat Anki harus diawali http:// atau https://.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

async fn invoke_anki(
    client: &Client,
    url: &str,
    api_key: Option<&str>,
    action: &str,
    params: Option<Value>,
) -> HareadResult<Value> {
    let payload = AnkiRequest {
        action,
        version: 6,
        key: api_key.map(str::trim).filter(|s| !s.is_empty()),
        params,
    };
    let resp = client
        .post(url)
        .json(&payload)
        .send()
        .await
        .map_err(|_| {
            HareadError::ServiceError(
                "Tidak dapat terhubung ke Anki. Pastikan aplikasi Anki dan pengaya AnkiConnect sedang berjalan."
                    .to_string(),
            )
        })?;

    if !resp.status().is_success() {
        return Err(HareadError::ServiceError(format!(
            "Anki menolak permintaan (status {}).",
            resp.status().as_u16()
        )));
    }

    let parsed: AnkiResponse = resp
        .json()
        .await
        .map_err(|e| HareadError::ParseError(format!("Respons Anki tidak valid: {e}")))?;

    if let Some(err) = parsed.error {
        return Err(HareadError::ServiceError(err));
    }
    Ok(parsed.result)
}

/// Tests connectivity to local AnkiConnect and returns the available deck names.
pub async fn test_anki_connection(url: &str, api_key: Option<&str>) -> HareadResult<Vec<String>> {
    let clean_url = validate_anki_url(url)?;
    let client = build_client()?;
    let _ver = invoke_anki(&client, &clean_url, api_key, "version", None).await?;
    let decks_val = invoke_anki(&client, &clean_url, api_key, "deckNames", None).await?;
    let decks = decks_val
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(decks)
}

struct AnkiModelSpec<'a> {
    deck_name: &'a str,
    model_name: &'a str,
    fields: &'a [&'a str],
    front_tpl: &'a str,
    back_tpl: &'a str,
}

async fn ensure_deck_and_model(
    client: &Client,
    url: &str,
    api_key: Option<&str>,
    spec: &AnkiModelSpec<'_>,
) -> HareadResult<()> {
    let _ = invoke_anki(
        client,
        url,
        api_key,
        "createDeck",
        Some(json!({ "deck": spec.deck_name })),
    )
    .await?;

    let models = invoke_anki(client, url, api_key, "modelNames", None).await?;
    let exists = models
        .as_array()
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(spec.model_name)));
    if !exists {
        let _ = invoke_anki(
            client,
            url,
            api_key,
            "createModel",
            Some(json!({
                "modelName": spec.model_name,
                "inOrderFields": spec.fields,
                "css": ".card { font-family: Georgia, serif; font-size: 18px; line-height: 1.6; text-align: left; color: #1c1c1e; background: #f6f6f4; padding: 20px; }",
                "cardTemplates": [{
                    "Name": "Kartu 1",
                    "Front": spec.front_tpl,
                    "Back": spec.back_tpl,
                }]
            })),
        )
        .await?;
    }
    Ok(())
}

/// Exports book notes/highlights into an Anki deck (creating the deck & card model automatically).
pub async fn send_notes_to_anki(
    url: &str,
    api_key: Option<&str>,
    deck_name: &str,
    items: &[(Note, String, String)], // (note, book_title, book_author)
) -> HareadResult<AnkiExportReport> {
    let clean_url = validate_anki_url(url)?;
    let deck = if deck_name.trim().is_empty() {
        "haread Catatan"
    } else {
        deck_name.trim()
    };
    let client = build_client()?;
    ensure_deck_and_model(
        &client,
        &clean_url,
        api_key,
        &AnkiModelSpec {
            deck_name: deck,
            model_name: MODEL_NOTE,
            fields: &["Quote", "Note", "Book", "Author", "Chapter", "Location"],
            front_tpl: "<blockquote>{{Quote}}</blockquote><br><small><i>{{Book}}</i> — {{Chapter}}</small>",
            back_tpl: "{{FrontSide}}<hr id=answer><div>{{Note}}</div><br><small>{{Author}} · {{Location}}</small>",
        },
    )
    .await?;

    let mut report = AnkiExportReport {
        deck_name: deck.to_string(),
        ..Default::default()
    };

    for (note, title, author) in items {
        let quote = if note.quote_text.trim().is_empty() {
            note.note_content.trim()
        } else {
            note.quote_text.trim()
        };
        if quote.is_empty() {
            continue;
        }
        let mut tags = vec!["haread".to_string()];
        for t in &note.tags {
            let clean = t.trim().replace(' ', "_");
            if !clean.is_empty() {
                tags.push(clean);
            }
        }
        let res = invoke_anki(
            &client,
            &clean_url,
            api_key,
            "addNote",
            Some(json!({
                "note": {
                    "deckName": deck,
                    "modelName": MODEL_NOTE,
                    "fields": {
                        "Quote": escape_anki_html(quote),
                        "Note": escape_anki_html(note.note_content.trim()),
                        "Book": escape_anki_html(title),
                        "Author": escape_anki_html(author),
                        "Chapter": escape_anki_html(&note.chapter_title),
                        "Location": format!("{:.1}%", note.percentage),
                    },
                    "options": { "allowDuplicate": false },
                    "tags": tags,
                }
            })),
        )
        .await;

        match res {
            Ok(_) => report.added += 1,
            Err(HareadError::ServiceError(msg))
                if msg.to_ascii_lowercase().contains("duplicate") =>
            {
                report.skipped_duplicates += 1;
            }
            Err(_) => report.failed += 1,
        }
    }

    Ok(report)
}

/// Exports saved vocabulary words into an Anki deck.
pub async fn send_vocab_to_anki(
    url: &str,
    api_key: Option<&str>,
    deck_name: &str,
    items: &[(VocabWord, String)], // (vocab, book_title)
) -> HareadResult<AnkiExportReport> {
    let clean_url = validate_anki_url(url)?;
    let deck = if deck_name.trim().is_empty() {
        "haread Kosakata"
    } else {
        deck_name.trim()
    };
    let client = build_client()?;
    ensure_deck_and_model(
        &client,
        &clean_url,
        api_key,
        &AnkiModelSpec {
            deck_name: deck,
            model_name: MODEL_VOCAB,
            fields: &["Word", "Sentence", "Definition", "Book", "Chapter"],
            front_tpl: "<b>{{Word}}</b><br><br>{{Sentence}}<br><br><small><i>{{Book}}</i> · {{Chapter}}</small>",
            back_tpl: "{{FrontSide}}<hr id=answer>{{Definition}}",
        },
    )
    .await?;

    let mut report = AnkiExportReport {
        deck_name: deck.to_string(),
        ..Default::default()
    };

    for (vocab, book_title) in items {
        let res = invoke_anki(
            &client,
            &clean_url,
            api_key,
            "addNote",
            Some(json!({
                "note": {
                    "deckName": deck,
                    "modelName": MODEL_VOCAB,
                    "fields": {
                        "Word": escape_anki_html(&vocab.word),
                        "Sentence": escape_anki_html(vocab.sentence.as_deref().unwrap_or("")),
                        "Definition": escape_anki_html(vocab.definition.as_deref().unwrap_or("")),
                        "Book": escape_anki_html(book_title),
                        "Chapter": escape_anki_html(vocab.chapter_title.as_deref().unwrap_or("")),
                    },
                    "options": { "allowDuplicate": false },
                    "tags": ["haread", "kosakata"],
                }
            })),
        )
        .await;

        match res {
            Ok(_) => report.added += 1,
            Err(HareadError::ServiceError(msg))
                if msg.to_ascii_lowercase().contains("duplicate") =>
            {
                report.skipped_duplicates += 1;
            }
            Err(_) => report.failed += 1,
        }
    }

    Ok(report)
}

fn escape_anki_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}
