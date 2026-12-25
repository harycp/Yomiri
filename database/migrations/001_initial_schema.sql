-- ============================================================================
-- yomiri — PostgreSQL Initial Schema (Manual Auth + Cloudinary + Cloudflare R2)
-- Standard PostgreSQL schema compatible with any free PostgreSQL host.
-- ============================================================================

create extension if not exists "pgcrypto";

create or replace function public.set_updated_at()
returns trigger
language plpgsql
as $$
begin
  new.updated_at = now();
  return new;
end;
$$;

-- ============================================================================
-- 1. Manual Authentication & Session Tables
-- ============================================================================
create table if not exists public.users (
  id uuid primary key default gen_random_uuid(),
  email text not null unique,
  display_name text not null default '',
  password_hash text not null,
  avatar_url text,
  email_verified_at timestamptz,
  is_active boolean not null default true,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create index if not exists idx_users_email on public.users(lower(email));

create table if not exists public.auth_sessions (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  device_id text not null,
  device_name text not null default '',
  platform text not null default 'desktop',
  refresh_token_hash text not null unique,
  expires_at timestamptz not null,
  revoked_at timestamptz,
  created_at timestamptz not null default now(),
  last_used_at timestamptz not null default now()
);

create index if not exists idx_auth_sessions_user on public.auth_sessions(user_id);

-- Fallback OTP storage when Redis is unavailable (primary OTP TTL lives in Upstash Redis)
create table if not exists public.auth_otps (
  id uuid primary key default gen_random_uuid(),
  email text not null,
  purpose text not null, -- 'verify_email' | 'login_otp' | 'reset_password'
  code_hash text not null,
  expires_at timestamptz not null,
  consumed_at timestamptz,
  created_at timestamptz not null default now()
);

create index if not exists idx_auth_otps_email_purpose on public.auth_otps(lower(email), purpose);

-- ============================================================================
-- 2. Library, Books, Shelves & Collections
--    Covers: Cloudinary (cover_url, cover_public_id)
--    Book Binaries: Local vault or Cloudflare R2 (remote_object_key)
-- ============================================================================
create table if not exists public.books (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  title text not null,
  author text not null default '',
  description text,
  md5 text not null,
  partial_md5 text,
  format text not null,
  publisher text,
  file_size bigint not null default 0,
  page_count integer not null default 0,
  remote_object_key text,
  cover_hash text,
  cover_url text,
  cover_public_id text,
  charset text,
  published_at text,
  identifier text,
  language text,
  subject text,
  rights text,
  isbn text,
  layout text not null default 'reflowable',
  is_favorite boolean not null default false,
  is_pinned boolean not null default false,
  added_at timestamptz not null default now(),
  last_opened_at timestamptz,
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create index if not exists idx_books_user_updated on public.books(user_id, updated_at desc);
create index if not exists idx_books_user_md5 on public.books(user_id, md5);

create table if not exists public.shelves (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  name text not null,
  sort_order integer not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create table if not exists public.shelf_books (
  user_id uuid not null references public.users(id) on delete cascade,
  shelf_id uuid not null references public.shelves(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  book_order integer not null default 0,
  updated_at timestamptz not null default now(),
  primary key (shelf_id, book_id)
);

create table if not exists public.collections (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  name text not null,
  sort_order integer not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create table if not exists public.collection_books (
  user_id uuid not null references public.users(id) on delete cascade,
  collection_id uuid not null references public.collections(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  sort_order integer not null default 0,
  updated_at timestamptz not null default now(),
  primary key (collection_id, book_id)
);

-- ============================================================================
-- 3. Reading Progress, Notes, Bookmarks, Vocabulary & Statistics
-- ============================================================================
create table if not exists public.reading_progress (
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  cfi text,
  xpath text,
  chapter_index integer not null default 0,
  chapter_href text,
  chapter_title text,
  percentage double precision not null default 0,
  page integer not null default 0,
  snippet_text text,
  device_id text,
  updated_at timestamptz not null default now(),
  primary key (user_id, book_id)
);

create table if not exists public.notes (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  chapter_title text not null default '',
  chapter_index integer not null default 0,
  quote_text text not null default '',
  cfi text,
  range_json jsonb not null default '{}'::jsonb,
  note_content text not null default '',
  content_format text not null default 'text',
  percentage double precision not null default 0,
  highlight_style text not null default 'background',
  color_hex text not null default '#e5c07b',
  tags jsonb not null default '[]'::jsonb,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create index if not exists idx_notes_user_updated on public.notes(user_id, updated_at desc);

create table if not exists public.bookmarks (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  cfi text,
  xpath text,
  label text not null default '',
  chapter_title text not null default '',
  percentage double precision not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create table if not exists public.vocab_words (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  word text not null,
  sentence text,
  definition text,
  chapter_title text,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);

create table if not exists public.reading_sessions (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  date_ymd text not null,
  duration_seconds bigint not null default 0,
  device_id text,
  updated_at timestamptz not null default now()
);

create index if not exists idx_reading_sessions_user_date on public.reading_sessions(user_id, date_ymd);

create table if not exists public.user_settings (
  user_id uuid primary key references public.users(id) on delete cascade,
  settings_json jsonb not null default '{}'::jsonb,
  updated_at timestamptz not null default now()
);

create table if not exists public.book_style_overrides (
  user_id uuid not null references public.users(id) on delete cascade,
  book_id uuid not null references public.books(id) on delete cascade,
  style_json jsonb not null default '{}'::jsonb,
  updated_at timestamptz not null default now(),
  primary key (user_id, book_id)
);

create table if not exists public.user_devices (
  id text not null,
  user_id uuid not null references public.users(id) on delete cascade,
  device_name text not null,
  platform text not null,
  app_version text not null,
  last_seen_at timestamptz not null default now(),
  primary key (user_id, id)
);
