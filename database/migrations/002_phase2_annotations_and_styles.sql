-- ============================================================================
-- yomiri — PostgreSQL Migration 002 (Phase 2 Annotations, Styles & Text Rules)
-- Maintains strict 1:1 schema parity with local SQLite v2 for Delta Sync.
-- ============================================================================

alter table public.bookmarks
  add column if not exists chapter_index integer not null default 0,
  add column if not exists page integer not null default 0;

alter table public.book_style_overrides
  add column if not exists enabled boolean not null default true,
  add column if not exists custom_css text not null default '';

create unique index if not exists idx_reading_sessions_user_book_date
  on public.reading_sessions(user_id, book_id, date_ymd);

create index if not exists idx_notes_book_chapter
  on public.notes(book_id, chapter_index);

create index if not exists idx_notes_content_format
  on public.notes(content_format);

create table if not exists public.text_rules (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid references public.books(id) on delete cascade,
  name text not null default '',
  pattern text not null,
  replacement text not null default '',
  action text not null default 'replace',
  is_regex boolean not null default false,
  case_sensitive boolean not null default false,
  highlight_color text,
  enabled boolean not null default true,
  sort_order integer not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create index if not exists idx_text_rules_user_updated
  on public.text_rules(user_id, updated_at desc);

drop trigger if exists trg_text_rules_updated_at on public.text_rules;
create trigger trg_text_rules_updated_at
  before update on public.text_rules
  for each row execute function public.set_updated_at();
