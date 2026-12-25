-- ============================================================================
-- yomiri — PostgreSQL Migration 003 (Phase 3 Full Delta Sync Parity)
-- Adds soft-delete tombstones (`deleted_at`), delta-pull indexes, and `plugins`
-- table for strict 1:1 parity with SQLite v3.
-- ============================================================================

-- 1. Soft-delete tombstones for relational & per-book tables
alter table public.shelf_books
  add column if not exists deleted_at timestamptz;

alter table public.collection_books
  add column if not exists deleted_at timestamptz;

alter table public.reading_progress
  add column if not exists deleted_at timestamptz;

alter table public.reading_sessions
  add column if not exists deleted_at timestamptz;

alter table public.book_style_overrides
  add column if not exists deleted_at timestamptz;

-- 2. Plugins table matching SQLite v1/v3 + user_id ownership
create table if not exists public.plugins (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  plugin_type text not null,
  display_name text not null,
  icon text,
  version text not null,
  config_json text not null default '{}',
  script_sha256 text not null,
  script_body text not null,
  enabled boolean not null default true,
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

-- 3. Delta-sync `(user_id, updated_at desc)` indexes across every synced entity
create index if not exists idx_shelves_user_updated
  on public.shelves(user_id, updated_at desc);

create index if not exists idx_shelf_books_user_updated
  on public.shelf_books(user_id, updated_at desc);

create index if not exists idx_collections_user_updated
  on public.collections(user_id, updated_at desc);

create index if not exists idx_collection_books_user_updated
  on public.collection_books(user_id, updated_at desc);

create index if not exists idx_reading_progress_user_updated
  on public.reading_progress(user_id, updated_at desc);

create index if not exists idx_bookmarks_user_updated
  on public.bookmarks(user_id, updated_at desc);

create index if not exists idx_vocab_words_user_updated
  on public.vocab_words(user_id, updated_at desc);

create index if not exists idx_reading_sessions_user_updated
  on public.reading_sessions(user_id, updated_at desc);

create index if not exists idx_user_settings_user_updated
  on public.user_settings(user_id, updated_at desc);

create index if not exists idx_book_style_overrides_user_updated
  on public.book_style_overrides(user_id, updated_at desc);

create index if not exists idx_plugins_user_updated
  on public.plugins(user_id, updated_at desc);

-- 4. Drop BEFORE UPDATE trigger on text_rules so server LWW upsert preserves client timestamps
drop trigger if exists trg_text_rules_updated_at on public.text_rules;
