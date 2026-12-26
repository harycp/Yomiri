//! PostgreSQL transactional Delta Sync adapter across all 14 yomiri entities with LWW conflict guards.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx_core::{error::Error as SqlxError, query::query, row::Row, types::Json};
use sqlx_postgres::PgPool;
use uuid::Uuid;
use yomiri_models::{
    Book, BookFormat, BookStyleOverride, Bookmark, Collection, CollectionBookLink, HighlightStyle,
    LayoutMode, Note, NoteContentFormat, PluginRecord, PluginType, ReadingProgress, ReadingSession,
    Shelf, ShelfBookLink, SyncDeltaBundle, SyncPushResponse, TextRule, UserSettings, VocabWord,
};

use crate::{
    modules::sync::ports::SyncStore,
    pkg::{
        database::PgDatabase,
        error::{AppError, AppResult},
    },
};

#[derive(Clone, Default)]
pub struct PostgresSyncRepository {
    db: PgDatabase,
}

impl PostgresSyncRepository {
    #[must_use]
    pub fn new(db: PgDatabase) -> Self {
        Self { db }
    }

    fn pool(&self) -> AppResult<&PgPool> {
        self.db.pool()
    }
}

fn parse_uuid(raw: &str) -> Uuid {
    Uuid::parse_str(raw.trim())
        .unwrap_or_else(|_| Uuid::new_v5(&Uuid::NAMESPACE_OID, raw.as_bytes()))
}

fn parse_opt_uuid(raw: Option<&str>) -> Option<Uuid> {
    raw.map(str::trim).filter(|s| !s.is_empty()).map(parse_uuid)
}

fn parse_format(raw: &str) -> BookFormat {
    BookFormat::from_extension(raw).unwrap_or(BookFormat::Epub)
}

fn parse_layout(raw: &str) -> LayoutMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "fixed" => LayoutMode::Fixed,
        _ => LayoutMode::Reflowable,
    }
}

fn layout_str(layout: LayoutMode) -> &'static str {
    match layout {
        LayoutMode::Fixed => "fixed",
        LayoutMode::Reflowable => "reflowable",
    }
}

fn plugin_type_str(pt: PluginType) -> &'static str {
    match pt {
        PluginType::Translation => "translation",
        PluginType::Dictionary => "dictionary",
        PluginType::Voice => "voice",
        PluginType::Ocr => "ocr",
        PluginType::Assistant => "assistant",
    }
}

fn parse_plugin_type(raw: &str) -> PluginType {
    match raw.trim().to_ascii_lowercase().as_str() {
        "dictionary" => PluginType::Dictionary,
        "voice" => PluginType::Voice,
        "ocr" => PluginType::Ocr,
        "assistant" => PluginType::Assistant,
        _ => PluginType::Translation,
    }
}

fn sync_err(ctx: &str, err: SqlxError) -> AppError {
    AppError::internal(format!("Sync PG error ({ctx}): {err}"))
}

impl SyncStore for PostgresSyncRepository {
    async fn push_delta(
        &self,
        user_id: Uuid,
        bundle: SyncDeltaBundle,
    ) -> AppResult<SyncPushResponse> {
        let pool = self.pool()?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| sync_err("begin push tx", e))?;

        let mut accepted = 0usize;
        let mut skipped = 0usize;

        for b in &bundle.books {
            let book_id = parse_uuid(&b.id);
            let res = query(
                "INSERT INTO public.books ( \
                    id, user_id, title, author, description, md5, partial_md5, format, \
                    publisher, file_size, page_count, remote_object_key, cover_hash, cover_url, \
                    cover_public_id, charset, published_at, identifier, language, subject, rights, \
                    isbn, layout, is_favorite, is_pinned, added_at, last_opened_at, updated_at, deleted_at \
                 ) VALUES ( \
                    $1, $2, $3, $4, $5, $6, $7, $8, \
                    $9, $10, $11, $12, $13, $14, \
                    $15, $16, $17, $18, $19, $20, $21, \
                    $22, $23, $24, $25, $26, $27, $28, $29 \
                 ) \
                 ON CONFLICT (id) DO UPDATE SET \
                    title = EXCLUDED.title, \
                    author = EXCLUDED.author, \
                    description = EXCLUDED.description, \
                    md5 = EXCLUDED.md5, \
                    partial_md5 = EXCLUDED.partial_md5, \
                    format = EXCLUDED.format, \
                    publisher = EXCLUDED.publisher, \
                    file_size = EXCLUDED.file_size, \
                    page_count = EXCLUDED.page_count, \
                    remote_object_key = COALESCE(EXCLUDED.remote_object_key, public.books.remote_object_key), \
                    cover_hash = COALESCE(EXCLUDED.cover_hash, public.books.cover_hash), \
                    cover_url = COALESCE(EXCLUDED.cover_url, public.books.cover_url), \
                    cover_public_id = COALESCE(EXCLUDED.cover_public_id, public.books.cover_public_id), \
                    charset = EXCLUDED.charset, \
                    published_at = EXCLUDED.published_at, \
                    identifier = EXCLUDED.identifier, \
                    language = EXCLUDED.language, \
                    subject = EXCLUDED.subject, \
                    rights = EXCLUDED.rights, \
                    isbn = EXCLUDED.isbn, \
                    layout = EXCLUDED.layout, \
                    is_favorite = EXCLUDED.is_favorite, \
                    is_pinned = EXCLUDED.is_pinned, \
                    last_opened_at = COALESCE(EXCLUDED.last_opened_at, public.books.last_opened_at), \
                    updated_at = EXCLUDED.updated_at, \
                    deleted_at = EXCLUDED.deleted_at \
                 WHERE public.books.user_id = EXCLUDED.user_id \
                   AND public.books.updated_at <= EXCLUDED.updated_at",
            )
            .bind(book_id)
            .bind(user_id)
            .bind(&b.title)
            .bind(&b.author)
            .bind(&b.description)
            .bind(&b.md5)
            .bind(&b.partial_md5)
            .bind(b.format.as_str())
            .bind(&b.publisher)
            .bind(b.file_size)
            .bind(b.page_count)
            .bind(&b.remote_object_key)
            .bind(&b.cover_hash)
            .bind(&b.cover_url)
            .bind(&b.cover_public_id)
            .bind(&b.charset)
            .bind(&b.published_at)
            .bind(&b.identifier)
            .bind(&b.language)
            .bind(&b.subject)
            .bind(&b.rights)
            .bind(&b.isbn)
            .bind(layout_str(b.layout))
            .bind(b.is_favorite)
            .bind(b.is_pinned)
            .bind(b.added_at)
            .bind(b.last_opened_at)
            .bind(b.updated_at)
            .bind(b.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert books", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for s in &bundle.shelves {
            let res = query(
                "INSERT INTO public.shelves (id, user_id, name, sort_order, created_at, updated_at, deleted_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT (id) DO UPDATE SET \
                   name = EXCLUDED.name, \
                   sort_order = EXCLUDED.sort_order, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.shelves.user_id = EXCLUDED.user_id \
                   AND public.shelves.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&s.id))
            .bind(user_id)
            .bind(&s.name)
            .bind(s.sort_order)
            .bind(s.created_at)
            .bind(s.updated_at)
            .bind(s.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert shelves", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for sb in &bundle.shelf_books {
            let res = query(
                "INSERT INTO public.shelf_books (user_id, shelf_id, book_id, book_order, updated_at, deleted_at) \
                 SELECT $1, $2, $3, $4, $5, $6 \
                 WHERE EXISTS (SELECT 1 FROM public.shelves WHERE id = $2 AND user_id = $1) \
                   AND EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $1) \
                 ON CONFLICT (shelf_id, book_id) DO UPDATE SET \
                   book_order = EXCLUDED.book_order, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.shelf_books.user_id = EXCLUDED.user_id \
                   AND public.shelf_books.updated_at <= EXCLUDED.updated_at",
            )
            .bind(user_id)
            .bind(parse_uuid(&sb.shelf_id))
            .bind(parse_uuid(&sb.book_id))
            .bind(sb.book_order)
            .bind(sb.updated_at)
            .bind(sb.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert shelf_books", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for c in &bundle.collections {
            let res = query(
                "INSERT INTO public.collections (id, user_id, name, sort_order, created_at, updated_at, deleted_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT (id) DO UPDATE SET \
                   name = EXCLUDED.name, \
                   sort_order = EXCLUDED.sort_order, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.collections.user_id = EXCLUDED.user_id \
                   AND public.collections.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&c.id))
            .bind(user_id)
            .bind(&c.name)
            .bind(c.sort_order)
            .bind(c.created_at)
            .bind(c.updated_at)
            .bind(c.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert collections", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for cb in &bundle.collection_books {
            let res = query(
                "INSERT INTO public.collection_books (user_id, collection_id, book_id, sort_order, updated_at, deleted_at) \
                 SELECT $1, $2, $3, $4, $5, $6 \
                 WHERE EXISTS (SELECT 1 FROM public.collections WHERE id = $2 AND user_id = $1) \
                   AND EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $1) \
                 ON CONFLICT (collection_id, book_id) DO UPDATE SET \
                   sort_order = EXCLUDED.sort_order, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.collection_books.user_id = EXCLUDED.user_id \
                   AND public.collection_books.updated_at <= EXCLUDED.updated_at",
            )
            .bind(user_id)
            .bind(parse_uuid(&cb.collection_id))
            .bind(parse_uuid(&cb.book_id))
            .bind(cb.sort_order)
            .bind(cb.updated_at)
            .bind(cb.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert collection_books", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for rp in &bundle.reading_progress {
            let res = query(
                "INSERT INTO public.reading_progress ( \
                    user_id, book_id, cfi, xpath, chapter_index, chapter_href, chapter_title, \
                    percentage, page, snippet_text, device_id, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $2 AND user_id = $1) \
                 ON CONFLICT (user_id, book_id) DO UPDATE SET \
                   cfi = EXCLUDED.cfi, \
                   xpath = EXCLUDED.xpath, \
                   chapter_index = EXCLUDED.chapter_index, \
                   chapter_href = EXCLUDED.chapter_href, \
                   chapter_title = EXCLUDED.chapter_title, \
                   percentage = EXCLUDED.percentage, \
                   page = EXCLUDED.page, \
                   snippet_text = EXCLUDED.snippet_text, \
                   device_id = EXCLUDED.device_id, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.reading_progress.updated_at <= EXCLUDED.updated_at",
            )
            .bind(user_id)
            .bind(parse_uuid(&rp.book_id))
            .bind(&rp.cfi)
            .bind(&rp.xpath)
            .bind(rp.chapter_index)
            .bind(&rp.chapter_href)
            .bind(&rp.chapter_title)
            .bind(rp.percentage)
            .bind(rp.page)
            .bind(&rp.snippet_text)
            .bind(&rp.device_id)
            .bind(rp.updated_at)
            .bind(rp.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert reading_progress", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for n in &bundle.notes {
            let range_val: Value = serde_json::from_str(&n.range_json)
                .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));
            let res = query(
                "INSERT INTO public.notes ( \
                    id, user_id, book_id, chapter_title, chapter_index, quote_text, cfi, \
                    range_json, note_content, content_format, percentage, highlight_style, \
                    color_hex, tags, created_at, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $2) \
                 ON CONFLICT (id) DO UPDATE SET \
                   chapter_title = EXCLUDED.chapter_title, \
                   chapter_index = EXCLUDED.chapter_index, \
                   quote_text = EXCLUDED.quote_text, \
                   cfi = EXCLUDED.cfi, \
                   range_json = EXCLUDED.range_json, \
                   note_content = EXCLUDED.note_content, \
                   content_format = EXCLUDED.content_format, \
                   percentage = EXCLUDED.percentage, \
                   highlight_style = EXCLUDED.highlight_style, \
                   color_hex = EXCLUDED.color_hex, \
                   tags = EXCLUDED.tags, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.notes.user_id = EXCLUDED.user_id \
                   AND public.notes.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&n.id))
            .bind(user_id)
            .bind(parse_uuid(&n.book_id))
            .bind(&n.chapter_title)
            .bind(n.chapter_index)
            .bind(&n.quote_text)
            .bind(&n.cfi)
            .bind(Json(range_val))
            .bind(&n.note_content)
            .bind(n.content_format.as_str())
            .bind(n.percentage)
            .bind(n.highlight_style.as_str())
            .bind(&n.color_hex)
            .bind(Json(&n.tags))
            .bind(n.created_at)
            .bind(n.updated_at)
            .bind(n.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert notes", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for bm in &bundle.bookmarks {
            let res = query(
                "INSERT INTO public.bookmarks ( \
                    id, user_id, book_id, cfi, xpath, label, chapter_title, chapter_index, \
                    page, percentage, created_at, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $2) \
                 ON CONFLICT (id) DO UPDATE SET \
                   cfi = EXCLUDED.cfi, \
                   xpath = EXCLUDED.xpath, \
                   label = EXCLUDED.label, \
                   chapter_title = EXCLUDED.chapter_title, \
                   chapter_index = EXCLUDED.chapter_index, \
                   page = EXCLUDED.page, \
                   percentage = EXCLUDED.percentage, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.bookmarks.user_id = EXCLUDED.user_id \
                   AND public.bookmarks.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&bm.id))
            .bind(user_id)
            .bind(parse_uuid(&bm.book_id))
            .bind(&bm.cfi)
            .bind(&bm.xpath)
            .bind(&bm.label)
            .bind(&bm.chapter_title)
            .bind(bm.chapter_index)
            .bind(bm.page)
            .bind(bm.percentage)
            .bind(bm.created_at)
            .bind(bm.updated_at)
            .bind(bm.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert bookmarks", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for vw in &bundle.vocab_words {
            let res = query(
                "INSERT INTO public.vocab_words ( \
                    id, user_id, book_id, word, sentence, definition, chapter_title, \
                    created_at, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $2) \
                 ON CONFLICT (id) DO UPDATE SET \
                   word = EXCLUDED.word, \
                   sentence = EXCLUDED.sentence, \
                   definition = EXCLUDED.definition, \
                   chapter_title = EXCLUDED.chapter_title, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.vocab_words.user_id = EXCLUDED.user_id \
                   AND public.vocab_words.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&vw.id))
            .bind(user_id)
            .bind(parse_uuid(&vw.book_id))
            .bind(&vw.word)
            .bind(&vw.sentence)
            .bind(&vw.definition)
            .bind(&vw.chapter_title)
            .bind(vw.created_at)
            .bind(vw.updated_at)
            .bind(vw.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert vocab_words", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for rs in &bundle.reading_sessions {
            let res = query(
                "INSERT INTO public.reading_sessions ( \
                    id, user_id, book_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $3 AND user_id = $2) \
                 ON CONFLICT (user_id, book_id, date_ymd) DO UPDATE SET \
                   duration_seconds = GREATEST(public.reading_sessions.duration_seconds, EXCLUDED.duration_seconds), \
                   device_id = COALESCE(EXCLUDED.device_id, public.reading_sessions.device_id), \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.reading_sessions.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&rs.id))
            .bind(user_id)
            .bind(parse_uuid(&rs.book_id))
            .bind(&rs.date_ymd)
            .bind(rs.duration_seconds)
            .bind(&rs.device_id)
            .bind(rs.updated_at)
            .bind(rs.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert reading_sessions", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        if let Some(settings) = &bundle.user_settings {
            let res = query(
                "INSERT INTO public.user_settings (user_id, settings_json, updated_at) \
                 VALUES ($1, $2, $3) \
                 ON CONFLICT (user_id) DO UPDATE SET \
                   settings_json = EXCLUDED.settings_json, \
                   updated_at = EXCLUDED.updated_at \
                 WHERE public.user_settings.updated_at <= EXCLUDED.updated_at",
            )
            .bind(user_id)
            .bind(Json(settings))
            .bind(settings.updated_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert user_settings", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for ov in &bundle.book_style_overrides {
            let res = query(
                "INSERT INTO public.book_style_overrides ( \
                    user_id, book_id, style_json, enabled, custom_css, updated_at, deleted_at \
                 ) \
                 SELECT $1, $2, $3, $4, $5, $6, $7 \
                 WHERE EXISTS (SELECT 1 FROM public.books WHERE id = $2 AND user_id = $1) \
                 ON CONFLICT (user_id, book_id) DO UPDATE SET \
                   style_json = EXCLUDED.style_json, \
                   enabled = EXCLUDED.enabled, \
                   custom_css = EXCLUDED.custom_css, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.book_style_overrides.updated_at <= EXCLUDED.updated_at",
            )
            .bind(user_id)
            .bind(parse_uuid(&ov.book_id))
            .bind(Json(&ov.style_patch))
            .bind(ov.enabled)
            .bind(&ov.custom_css)
            .bind(ov.updated_at)
            .bind(ov.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert book_style_overrides", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for tr in &bundle.text_rules {
            let res = query(
                "INSERT INTO public.text_rules ( \
                    id, user_id, book_id, name, pattern, replacement, action, is_regex, \
                    case_sensitive, highlight_color, enabled, sort_order, created_at, updated_at, deleted_at \
                 ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
                 ON CONFLICT (id) DO UPDATE SET \
                   book_id = EXCLUDED.book_id, \
                   name = EXCLUDED.name, \
                   pattern = EXCLUDED.pattern, \
                   replacement = EXCLUDED.replacement, \
                   action = EXCLUDED.action, \
                   is_regex = EXCLUDED.is_regex, \
                   case_sensitive = EXCLUDED.case_sensitive, \
                   highlight_color = EXCLUDED.highlight_color, \
                   enabled = EXCLUDED.enabled, \
                   sort_order = EXCLUDED.sort_order, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.text_rules.user_id = EXCLUDED.user_id \
                   AND public.text_rules.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&tr.id))
            .bind(user_id)
            .bind(parse_opt_uuid(tr.book_id.as_deref()))
            .bind(&tr.name)
            .bind(&tr.pattern)
            .bind(&tr.replacement)
            .bind(&tr.action)
            .bind(tr.is_regex)
            .bind(tr.case_sensitive)
            .bind(&tr.highlight_color)
            .bind(tr.enabled)
            .bind(tr.sort_order)
            .bind(tr.created_at)
            .bind(tr.updated_at)
            .bind(tr.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert text_rules", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        for pl in &bundle.plugins {
            let res = query(
                "INSERT INTO public.plugins ( \
                    id, user_id, plugin_type, display_name, icon, version, config_json, \
                    script_sha256, script_body, enabled, updated_at, deleted_at \
                 ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
                 ON CONFLICT (id) DO UPDATE SET \
                   plugin_type = EXCLUDED.plugin_type, \
                   display_name = EXCLUDED.display_name, \
                   icon = EXCLUDED.icon, \
                   version = EXCLUDED.version, \
                   config_json = EXCLUDED.config_json, \
                   script_sha256 = EXCLUDED.script_sha256, \
                   script_body = EXCLUDED.script_body, \
                   enabled = EXCLUDED.enabled, \
                   updated_at = EXCLUDED.updated_at, \
                   deleted_at = EXCLUDED.deleted_at \
                 WHERE public.plugins.user_id = EXCLUDED.user_id \
                   AND public.plugins.updated_at <= EXCLUDED.updated_at",
            )
            .bind(parse_uuid(&pl.id))
            .bind(user_id)
            .bind(plugin_type_str(pl.plugin_type))
            .bind(&pl.display_name)
            .bind(&pl.icon)
            .bind(&pl.version)
            .bind(&pl.config_json)
            .bind(&pl.script_sha256)
            .bind(&pl.script_body)
            .bind(pl.enabled)
            .bind(pl.updated_at)
            .bind(pl.deleted_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| sync_err("upsert plugins", e))?;
            if res.rows_affected() > 0 {
                accepted += 1;
            } else {
                skipped += 1;
            }
        }

        tx.commit()
            .await
            .map_err(|e| sync_err("commit push tx", e))?;

        Ok(SyncPushResponse {
            server_time: Utc::now(),
            accepted_records: accepted,
            skipped_conflicts: skipped,
        })
    }

    async fn pull_delta(
        &self,
        user_id: Uuid,
        device_id: &str,
        since: Option<DateTime<Utc>>,
    ) -> AppResult<SyncDeltaBundle> {
        let pool = self.pool()?;
        let uid_str = user_id.to_string();

        let book_rows = query(
            "SELECT id, title, author, description, md5, partial_md5, format, publisher, \
                    file_size, page_count, remote_object_key, cover_hash, cover_url, cover_public_id, \
                    charset, published_at, identifier, language, subject, rights, isbn, layout, \
                    is_favorite, is_pinned, added_at, last_opened_at, updated_at, deleted_at \
             FROM public.books \
             WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull books", e))?;

        let books = book_rows
            .into_iter()
            .map(|r| Book {
                id: r.get::<Uuid, _>("id").to_string(),
                user_id: Some(uid_str.clone()),
                title: r.get("title"),
                author: r.get("author"),
                description: r.get("description"),
                md5: r.get("md5"),
                partial_md5: r.get("partial_md5"),
                format: parse_format(r.get("format")),
                publisher: r.get("publisher"),
                file_size: r.get("file_size"),
                page_count: r.get("page_count"),
                local_path: None,
                remote_object_key: r.get("remote_object_key"),
                cover_hash: r.get("cover_hash"),
                cover_url: r.get("cover_url"),
                cover_public_id: r.get("cover_public_id"),
                charset: r.get("charset"),
                published_at: r.get("published_at"),
                identifier: r.get("identifier"),
                language: r.get("language"),
                subject: r.get("subject"),
                rights: r.get("rights"),
                isbn: r.get("isbn"),
                layout: parse_layout(r.get("layout")),
                is_favorite: r.get("is_favorite"),
                is_pinned: r.get("is_pinned"),
                added_at: r.get("added_at"),
                last_opened_at: r.get("last_opened_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let shelf_rows = query(
            "SELECT id, name, sort_order, created_at, updated_at, deleted_at \
             FROM public.shelves WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull shelves", e))?;

        let shelves = shelf_rows
            .into_iter()
            .map(|r| Shelf {
                id: r.get::<Uuid, _>("id").to_string(),
                user_id: Some(uid_str.clone()),
                name: r.get("name"),
                sort_order: r.get("sort_order"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let sb_rows = query(
            "SELECT shelf_id, book_id, book_order, updated_at, deleted_at \
             FROM public.shelf_books WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull shelf_books", e))?;

        let shelf_books = sb_rows
            .into_iter()
            .map(|r| ShelfBookLink {
                shelf_id: r.get::<Uuid, _>("shelf_id").to_string(),
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                book_order: r.get("book_order"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let col_rows = query(
            "SELECT id, name, sort_order, created_at, updated_at, deleted_at \
             FROM public.collections WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull collections", e))?;

        let collections = col_rows
            .into_iter()
            .map(|r| Collection {
                id: r.get::<Uuid, _>("id").to_string(),
                user_id: Some(uid_str.clone()),
                name: r.get("name"),
                sort_order: r.get("sort_order"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let cb_rows = query(
            "SELECT collection_id, book_id, sort_order, updated_at, deleted_at \
             FROM public.collection_books WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull collection_books", e))?;

        let collection_books = cb_rows
            .into_iter()
            .map(|r| CollectionBookLink {
                collection_id: r.get::<Uuid, _>("collection_id").to_string(),
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                sort_order: r.get("sort_order"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let rp_rows = query(
            "SELECT book_id, cfi, xpath, chapter_index, chapter_href, chapter_title, \
                    percentage, page, snippet_text, device_id, updated_at, deleted_at \
             FROM public.reading_progress WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull reading_progress", e))?;

        let reading_progress = rp_rows
            .into_iter()
            .map(|r| ReadingProgress {
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                user_id: Some(uid_str.clone()),
                cfi: r.get("cfi"),
                xpath: r.get("xpath"),
                chapter_index: r.get("chapter_index"),
                chapter_href: r.get("chapter_href"),
                chapter_title: r.get("chapter_title"),
                percentage: r.get("percentage"),
                page: r.get("page"),
                snippet_text: r.get("snippet_text"),
                device_id: r.get("device_id"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let note_rows = query(
            "SELECT id, book_id, chapter_title, chapter_index, quote_text, cfi, range_json, \
                    note_content, content_format, percentage, highlight_style, color_hex, tags, \
                    created_at, updated_at, deleted_at \
             FROM public.notes WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull notes", e))?;

        let notes = note_rows
            .into_iter()
            .map(|r| {
                let Json(range_val): Json<Value> = r.get("range_json");
                let Json(tags): Json<Vec<String>> = r.get("tags");
                Note {
                    id: r.get::<Uuid, _>("id").to_string(),
                    book_id: r.get::<Uuid, _>("book_id").to_string(),
                    user_id: Some(uid_str.clone()),
                    chapter_title: r.get("chapter_title"),
                    chapter_index: r.get("chapter_index"),
                    quote_text: r.get("quote_text"),
                    cfi: r.get("cfi"),
                    range_json: range_val.to_string(),
                    note_content: r.get("note_content"),
                    content_format: NoteContentFormat::parse(r.get("content_format")),
                    percentage: r.get("percentage"),
                    highlight_style: HighlightStyle::parse(r.get("highlight_style")),
                    color_hex: r.get("color_hex"),
                    tags,
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                    deleted_at: r.get("deleted_at"),
                }
            })
            .collect();

        let bm_rows = query(
            "SELECT id, book_id, cfi, xpath, label, chapter_title, chapter_index, page, \
                    percentage, created_at, updated_at, deleted_at \
             FROM public.bookmarks WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull bookmarks", e))?;

        let bookmarks = bm_rows
            .into_iter()
            .map(|r| Bookmark {
                id: r.get::<Uuid, _>("id").to_string(),
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                user_id: Some(uid_str.clone()),
                cfi: r.get("cfi"),
                xpath: r.get("xpath"),
                label: r.get("label"),
                chapter_title: r.get("chapter_title"),
                chapter_index: r.get("chapter_index"),
                page: r.get("page"),
                percentage: r.get("percentage"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let vw_rows = query(
            "SELECT id, book_id, word, sentence, definition, chapter_title, created_at, updated_at, deleted_at \
             FROM public.vocab_words WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull vocab_words", e))?;

        let vocab_words = vw_rows
            .into_iter()
            .map(|r| VocabWord {
                id: r.get::<Uuid, _>("id").to_string(),
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                user_id: Some(uid_str.clone()),
                word: r.get("word"),
                sentence: r.get("sentence"),
                definition: r.get("definition"),
                chapter_title: r.get("chapter_title"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let rs_rows = query(
            "SELECT id, book_id, date_ymd, duration_seconds, device_id, updated_at, deleted_at \
             FROM public.reading_sessions WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull reading_sessions", e))?;

        let reading_sessions = rs_rows
            .into_iter()
            .map(|r| ReadingSession {
                id: r.get::<Uuid, _>("id").to_string(),
                book_id: r.get::<Uuid, _>("book_id").to_string(),
                user_id: Some(uid_str.clone()),
                date_ymd: r.get("date_ymd"),
                duration_seconds: r.get("duration_seconds"),
                device_id: r.get("device_id"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let settings_row = query(
            "SELECT settings_json FROM public.user_settings \
             WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2) LIMIT 1",
        )
        .bind(user_id)
        .bind(since)
        .fetch_optional(pool)
        .await
        .map_err(|e| sync_err("pull user_settings", e))?;

        let user_settings = settings_row.and_then(|r| {
            let Json(val): Json<Value> = r.get("settings_json");
            serde_json::from_value::<UserSettings>(val).ok()
        });

        let ov_rows = query(
            "SELECT book_id, style_json, enabled, custom_css, updated_at, deleted_at \
             FROM public.book_style_overrides WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull book_style_overrides", e))?;

        let book_style_overrides = ov_rows
            .into_iter()
            .map(|r| {
                let Json(style_patch): Json<Value> = r.get("style_json");
                BookStyleOverride {
                    book_id: r.get::<Uuid, _>("book_id").to_string(),
                    enabled: r.get("enabled"),
                    style_patch,
                    custom_css: r.get("custom_css"),
                    updated_at: r.get("updated_at"),
                    deleted_at: r.get("deleted_at"),
                }
            })
            .collect();

        let tr_rows = query(
            "SELECT id, book_id, name, pattern, replacement, action, is_regex, case_sensitive, \
                    highlight_color, enabled, sort_order, created_at, updated_at, deleted_at \
             FROM public.text_rules WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull text_rules", e))?;

        let text_rules = tr_rows
            .into_iter()
            .map(|r| TextRule {
                id: r.get::<Uuid, _>("id").to_string(),
                book_id: r.get::<Option<Uuid>, _>("book_id").map(|u| u.to_string()),
                name: r.get("name"),
                pattern: r.get("pattern"),
                replacement: r.get("replacement"),
                action: r.get("action"),
                is_regex: r.get("is_regex"),
                case_sensitive: r.get("case_sensitive"),
                highlight_color: r.get("highlight_color"),
                enabled: r.get("enabled"),
                sort_order: r.get("sort_order"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        let pl_rows = query(
            "SELECT id, plugin_type, display_name, icon, version, config_json, script_sha256, \
                    script_body, enabled, updated_at, deleted_at \
             FROM public.plugins WHERE user_id = $1 AND ($2::timestamptz IS NULL OR updated_at > $2)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(pool)
        .await
        .map_err(|e| sync_err("pull plugins", e))?;

        let plugins = pl_rows
            .into_iter()
            .map(|r| PluginRecord {
                id: r.get::<Uuid, _>("id").to_string(),
                user_id: Some(uid_str.clone()),
                plugin_type: parse_plugin_type(r.get("plugin_type")),
                display_name: r.get("display_name"),
                icon: r.get("icon"),
                version: r.get("version"),
                config_json: r.get("config_json"),
                script_sha256: r.get("script_sha256"),
                script_body: r.get("script_body"),
                enabled: r.get("enabled"),
                updated_at: r.get("updated_at"),
                deleted_at: r.get("deleted_at"),
            })
            .collect();

        Ok(SyncDeltaBundle {
            device_id: device_id.to_string(),
            generated_at: Utc::now(),
            books,
            shelves,
            shelf_books,
            collections,
            collection_books,
            reading_progress,
            notes,
            bookmarks,
            vocab_words,
            reading_sessions,
            user_settings,
            book_style_overrides,
            text_rules,
            plugins,
        })
    }
}
