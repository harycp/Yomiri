import { version as appVersion } from "../../package.json";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type AppTheme = "obsidian_dark" | "paper_light" | "warm_sepia";
export type ReaderViewMode = "single" | "double" | "scroll";
export type WritingDirection = "ltr" | "rtl" | "verticalrl";
export type HighlightStyle =
  "background" | "underline" | "strikethrough" | "wavy";
export type NoteContentFormat = "text" | "markdown" | "html" | "ink_svg";

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
  vault_path: string;
  protocol_origin: string;
  engine: string;
}

export interface Book {
  id: string;
  title: string;
  author: string;
  description?: string | null;
  md5: string;
  partial_md5?: string | null;
  format: string;
  publisher?: string | null;
  file_size: number;
  page_count: number;
  local_path?: string | null;
  remote_object_key?: string | null;
  cover_hash?: string | null;
  cover_url?: string | null;
  cover_public_id?: string | null;
  published_at?: string | null;
  subject?: string | null;
  language?: string | null;
  isbn?: string | null;
  layout: "reflowable" | "fixed";
  is_favorite: boolean;
  is_pinned: boolean;
  added_at: string;
  last_opened_at?: string | null;
  updated_at: string;
  deleted_at?: string | null;
}

export interface BookMetadata {
  title: string;
  author: string;
  description?: string | null;
  publisher?: string | null;
  language?: string | null;
  isbn?: string | null;
  page_count: number;
  layout: "reflowable" | "fixed";
}

export interface TocNode {
  id: string;
  label: string;
  href: string;
  section_index?: number | null;
  children: TocNode[];
}

export interface SectionInfo {
  index: number;
  id: string;
  href: string;
  title?: string | null;
  byte_size: number;
}

export interface SectionPayload {
  index: number;
  href: string;
  html: string;
  base_path: string;
  scoped_css?: string[];
}

export interface BookSearchMatch {
  section_index: number;
  section_title: string;
  snippet: string;
  match_text: string;
  occurrence_in_section: number;
}

export interface ReadingProgress {
  book_id: string;
  user_id?: string | null;
  cfi?: string | null;
  xpath?: string | null;
  chapter_index: number;
  chapter_href?: string | null;
  chapter_title?: string | null;
  percentage: number;
  page: number;
  snippet_text?: string | null;
  device_id?: string | null;
  updated_at: string;
}

export interface OpenedBookSession {
  book: Book;
  metadata: BookMetadata;
  layout: "reflowable" | "fixed";
  toc: TocNode[];
  sections: SectionInfo[];
  progress?: ReadingProgress | null;
  page_dimensions?: [number, number][];
}

export interface FixedTextSpan {
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface FixedPageMeta {
  pageIndex: number;
  width?: number | null;
  height?: number | null;
  notes?: string | null;
  textOverlay: FixedTextSpan[];
}

export interface OcrWord {
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
  confidence: number;
}

export interface OcrLine {
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
  words: OcrWord[];
}

export interface OcrPageResult {
  bookId: string;
  pageIndex: number;
  engine: string;
  lang: string;
  width: number;
  height: number;
  plainText: string;
  lines: OcrLine[];
  updatedAt: string;
}

export interface OcrLangOption {
  code: string;
  label: string;
}

export interface OcrEngineInfo {
  id: string;
  label: string;
  available: boolean;
  offline: boolean;
  languages: OcrLangOption[];
}

export interface OcrCapabilities {
  engines: OcrEngineInfo[];
  defaultEngine?: string | null;
  defaultLang: string;
}

export interface Shelf {
  id: string;
  name: string;
  sort_order: number;
}

export interface TextAnchor {
  spine_index: number;
  cfi_range?: string | null;
  text_position: { start: number; end: number };
  text_quote: { exact: string; prefix: string; suffix: string };
}

export interface PdfHighlightRange {
  page: number;
  coords: [number, number, number, number][];
}

export type InkToolKind = "pen" | "highlighter";
export type InkLineStyle = "solid" | "dashed" | "dotted";
export type InkShapeKind = "rect" | "circle" | "ellipse" | "line" | "arrow";

export type InkObject =
  | {
      kind: "stroke";
      id: string;
      tool: InkToolKind;
      color: string;
      opacity: number;
      width_norm: number;
      dash: InkLineStyle;
      points: [number, number, number][];
    }
  | {
      kind: "shape";
      id: string;
      shape: InkShapeKind;
      color: string;
      opacity: number;
      width_norm: number;
      dash: InkLineStyle;
      x1: number;
      y1: number;
      x2: number;
      y2: number;
    }
  | {
      kind: "free_text";
      id: string;
      x: number;
      y: number;
      font_size_norm: number;
      font_family: string;
      color: string;
      text: string;
    };

export interface PdfInkPage {
  book_id: string;
  page_index: number;
  items: InkObject[];
  updated_at?: string | null;
}

export interface Note {
  id: string;
  book_id: string;
  user_id?: string | null;
  chapter_title: string;
  chapter_index: number;
  quote_text: string;
  cfi?: string | null;
  range_json: string;
  note_content: string;
  content_format: NoteContentFormat;
  percentage: number;
  highlight_style: HighlightStyle;
  color_hex: string;
  tags: string[];
  created_at: string;
  updated_at: string;
  deleted_at?: string | null;
}

export interface NoteFilter {
  book_id?: string | null;
  chapter_index?: number | null;
  kind?: "all" | "notes" | "highlights";
  tags?: string[];
  highlight_style?: HighlightStyle | null;
  color_hex?: string | null;
  query?: string | null;
  sort_by?: "date_desc" | "date_asc" | "progress_asc" | "progress_desc";
}

export interface Bookmark {
  id: string;
  book_id: string;
  user_id?: string | null;
  cfi?: string | null;
  xpath?: string | null;
  label: string;
  chapter_title: string;
  chapter_index: number;
  page: number;
  percentage: number;
  created_at: string;
  updated_at: string;
  deleted_at?: string | null;
}

export interface TextColorWordGroup {
  id: string;
  label: string;
  words: string[];
  color_hex: string;
  whole_word: boolean;
  enabled: boolean;
}

export interface TextColorConfig {
  enabled: boolean;
  quoted: boolean;
  bracketed: boolean;
  punctuation: boolean;
  symbol: boolean;
  number: boolean;
  latin: boolean;
  word_groups: TextColorWordGroup[];
}

export interface ReaderTypography {
  font_family: string;
  sub_font_family: string;
  font_size_px: number;
  line_height: number;
  letter_spacing_px: number;
  paragraph_spacing_px: number;
  margin_horizontal_px: number;
  margin_vertical_px: number;
  page_gap_px: number;
  text_align: string;
  view_mode: ReaderViewMode;
  direction: WritingDirection;
  paragraph_indent: boolean;
  bold_text: boolean;
  italic_text: boolean;
  preset_theme: string;
  custom_bg_hex: string;
  custom_fg_hex: string;
  brightness: number;
  bionic_reading: boolean;
  reading_ruler: boolean;
  reading_ruler_mode: "stepped" | "pointer";
  reading_ruler_opacity: number;
  paragraph_focus: boolean;
  paragraph_focus_zen_card: boolean;
  rsvp_wpm: number;
  auto_scroll_speed: number;
  zh_convert: "none" | "s2t" | "t2s" | "s2tw" | "s2twp" | "s2hk";
  text_color: TextColorConfig;
  select_action: "popover" | "highlight" | "note" | "copy" | "search";
  page_turn_mode?: "curl" | "slide" | "none";
  paper_texture?: boolean;
  page_turn_sound?: boolean;
  page_turn_sound_volume?: number;
}

export interface BookStyleOverride {
  book_id: string;
  enabled: boolean;
  style_patch: Partial<ReaderTypography>;
  custom_css: string;
  updated_at: string;
}

export interface TextRule {
  id: string;
  book_id?: string | null;
  name: string;
  pattern: string;
  replacement: string;
  action: "replace" | "delete" | "highlight";
  is_regex: boolean;
  case_sensitive: boolean;
  highlight_color?: string | null;
  enabled: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
  deleted_at?: string | null;
}

export interface CustomFont {
  id: string;
  family_name: string;
  file_name: string;
  format: string;
  file_size: number;
  created_at: string;
}

export interface UserSettings {
  theme: AppTheme;
  locale: string;
  typography: ReaderTypography;
  auto_sync_enabled: boolean;
  auto_snapshot_limit: number;
  sidebar_collapsed: boolean;
  daily_goal_minutes: number;
  custom_app_css: string;
  custom_book_css: string;
  note_tags: string[];
  web_search_url: string;
  kindle_email: string;
  shortcuts?: Record<string, string[]>;
  auto_check_updates?: boolean;
  update_channel?: string;
  skipped_update_version?: string;
  update_repo?: string;
  updated_at: string;
}

// =============================================================================
// Phase 5 Domain Types: Local Dictionaries, Vocab, OPDS, KOReader,
// Obsidian/Anki Export, App Lock & Updates
// =============================================================================

export interface LocalDictionary {
  id: string;
  name: string;
  format: string;
  dir_name: string;
  entry_file: string;
  companion_files: string[];
  entry_count: number;
  enabled: boolean;
  priority: number;
  created_at: string;
  updated_at: string;
}

export interface DictionaryEntry {
  dictionary_id: string;
  dictionary_name: string;
  headword: string;
  html: string;
  plain_text: string;
  scoped_css: string[];
}

export interface DictionaryLookupResult {
  query: string;
  entries: DictionaryEntry[];
  suggestions: string[];
}

export interface VocabWord {
  id: string;
  book_id: string;
  user_id?: string | null;
  word: string;
  sentence?: string | null;
  definition?: string | null;
  chapter_title?: string | null;
  created_at: string;
  updated_at: string;
  deleted_at?: string | null;
}

export interface VocabWordWithBook extends VocabWord {
  book_title: string;
  book_author: string;
}

export interface VocabQuery {
  book_id?: string | null;
  search?: string | null;
  limit?: number | null;
}

export interface OpdsCatalog {
  id: string;
  name: string;
  url: string;
  username: string;
  allow_local_network: boolean;
  created_at: string;
  updated_at: string;
}

export interface OpdsCatalogView extends OpdsCatalog {
  has_password: boolean;
}

export interface OpdsLink {
  href: string;
  rel: string;
  mime_type: string;
  title?: string | null;
  format_ext?: string | null;
}

export interface OpdsEntry {
  id: string;
  title: string;
  authors: string[];
  summary?: string | null;
  publisher?: string | null;
  language?: string | null;
  published?: string | null;
  updated?: string | null;
  cover_url?: string | null;
  thumbnail_url?: string | null;
  is_navigation: boolean;
  navigation_href?: string | null;
  acquisitions: OpdsLink[];
}

export interface OpdsFeed {
  title: string;
  url: string;
  search_url?: string | null;
  next_url?: string | null;
  prev_url?: string | null;
  entries: OpdsEntry[];
}

export interface KoreaderConfig {
  enabled: boolean;
  server_url: string;
  username: string;
  auto_sync: boolean;
  last_synced_at?: string | null;
}

export interface KoreaderConfigView extends KoreaderConfig {
  has_password: boolean;
}

export interface KoreaderSyncReport {
  checked_books: number;
  pushed: number;
  pulled: number;
  unchanged: number;
  errors: string[];
  synced_at?: string | null;
}

export interface IntegrationsConfig {
  obsidian_enabled: boolean;
  obsidian_folder: string;
  obsidian_auto_sync: boolean;
  obsidian_include_frontmatter: boolean;
  anki_enabled: boolean;
  anki_url: string;
  anki_deck_name: string;
  anki_vocab_deck_name: string;
}

export interface IntegrationsConfigView extends IntegrationsConfig {
  has_anki_api_key: boolean;
}

export interface ObsidianExportReport {
  files_written: number;
  notes_exported: number;
  folder: string;
}

export interface AnkiExportReport {
  added: number;
  skipped_duplicates: number;
  failed: number;
  deck_name: string;
}

export type AppLockMode = "pin" | "password";

export interface AppLockConfig {
  enabled: boolean;
  mode: AppLockMode;
  lock_on_startup: boolean;
  idle_timeout_minutes: number;
}

export interface AppLockStatus extends AppLockConfig {
  has_secret: boolean;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string;
  has_update: boolean;
  release_name: string;
  release_notes: string;
  release_url: string;
  published_at?: string | null;
  is_prerelease: boolean;
}

export interface StatBucketPoint {
  label: string;
  start_ymd: string;
  end_ymd: string;
  duration_seconds: number;
}

export interface HeatmapDay {
  date_ymd: string;
  duration_seconds: number;
  level: number;
  books_read: string[];
}

export interface BookReadingStat {
  book_id: string;
  title: string;
  author: string;
  cover_hash?: string | null;
  percentage: number;
  total_seconds: number;
}

export interface ReadingStatsSummary {
  books_finished: number;
  books_in_progress: number;
  books_total: number;
  total_seconds: number;
  today_seconds: number;
  last_7_days_seconds: number;
  current_streak_days: number;
  longest_streak_days: number;
  active_days: number;
  daily_average_seconds: number;
  total_notes: number;
  total_highlights: number;
  total_bookmarks: number;
  bucket_granularity: string;
  chart_points: StatBucketPoint[];
  heatmap: HeatmapDay[];
  top_books: BookReadingStat[];
}

export interface HdzInspectReport {
  source_path: string;
  book_title: string;
  book_author: string;
  md5: string;
  existing_book_id?: string | null;
  existing_book_title?: string | null;
  notes_count: number;
  bookmarks_count: number;
  vocab_count: number;
}

export interface ImportReport {
  imported_notes: number;
  imported_bookmarks: number;
  imported_vocab: number;
  skipped_book: boolean;
  skipped_duplicates: number;
  unmatched_books: string[];
  book_id?: string | null;
}

export interface SnapshotInfo {
  file_name: string;
  created_at: string;
  size_bytes: number;
}

export interface AiProviderPreset {
  id: string;
  display_name: string;
  base_url: string;
  default_model: string;
  free_tier_note: string;
}

// =============================================================================
// Phase 3 Types: Gateway Auth, Multi-Cloud Sync, Metadata & Send-to-Kindle
// =============================================================================

export interface AuthUser {
  id: string;
  email: string;
  displayName: string;
  avatarUrl?: string | null;
  emailVerifiedAt?: string | null;
  createdAt: string;
}

export interface AuthSessionStatus {
  authenticated: boolean;
  needsReauth: boolean;
  user?: AuthUser | null;
  deviceId: string;
  gatewayUrl: string;
}

export type ConflictStrategy = "lastwritewins" | "preferlocal" | "prefercloud";
export type SyncProviderKind =
  "none" | "yomiri_cloud" | "web_dav" | "s3_r2" | "local_folder";

export interface SyncConfig {
  provider: SyncProviderKind;
  gateway_url: string;
  conflict_strategy: ConflictStrategy;
  auto_sync_on_startup: boolean;
  auto_sync_on_book_close: boolean;
  auto_sync_interval_minutes: number;
  auto_upload_books: boolean;
  auto_download_books: boolean;
  auto_upload_covers: boolean;
  webdav_url: string;
  webdav_username: string;
  webdav_root_path: string;
  s3_endpoint: string;
  s3_region: string;
  s3_bucket: string;
  s3_access_key_id: string;
  s3_prefix: string;
  s3_force_path_style: boolean;
  local_folder_path: string;
  smtp_email: string;
  needs_reauth: boolean;
  last_sync_at?: string | null;
  last_sync_status: string;
  last_error?: string | null;
}

export interface SyncConfigView {
  config: SyncConfig;
  device_id: string;
  has_webdav_password: boolean;
  has_s3_secret_key: boolean;
  has_smtp_password: boolean;
}

export interface SyncReport {
  pushed_records: number;
  pulled_records: number;
  conflicts_resolved: number;
  uploaded_files: number;
  downloaded_files: number;
  synced_at?: string | null;
  status_message: string;
}

export interface ConnectionTestResult {
  ok: boolean;
  provider: SyncProviderKind;
  latency_ms: number;
  message: string;
}

export interface UserDevice {
  id: string;
  user_id: string;
  device_name: string;
  platform: string;
  app_version: string;
  last_seen_at: string;
  is_current: boolean;
}

export interface MetadataSearchQuery {
  isbn?: string | null;
  title?: string | null;
  author?: string | null;
  limit?: number | null;
}

export interface MetadataCandidate {
  source: string;
  title: string;
  author: string;
  description?: string | null;
  publisher?: string | null;
  published_at?: string | null;
  isbn?: string | null;
  language?: string | null;
  subject?: string | null;
  cover_url?: string | null;
}

export interface BookDetailsPatch {
  book_id: string;
  title: string;
  author: string;
  description?: string | null;
  publisher?: string | null;
  published_at?: string | null;
  isbn?: string | null;
  language?: string | null;
  subject?: string | null;
  cover_url?: string | null;
}

export type SendToKindleMode = "gateway" | "personal_smtp";

export interface SendToKindlePayload {
  book_id: string;
  recipient_email: string;
  mode: SendToKindleMode;
}

export interface SendToKindleResult {
  ok: boolean;
  recipient_email: string;
  message: string;
}

export interface SyncEventPayload {
  provider: SyncProviderKind;
  lastSyncAt?: string | null;
  lastSyncStatus: string;
  lastError?: string | null;
  needsReauth: boolean;
  report?: SyncReport | null;
}

export const DEFAULT_SYNC_CONFIG: SyncConfig = {
  provider: "none",
  gateway_url: "http://127.0.0.1:8787",
  conflict_strategy: "lastwritewins",
  auto_sync_on_startup: true,
  auto_sync_on_book_close: true,
  auto_sync_interval_minutes: 0,
  auto_upload_books: true,
  auto_download_books: false,
  auto_upload_covers: true,
  webdav_url: "",
  webdav_username: "",
  webdav_root_path: "/yomiri-sync",
  s3_endpoint: "",
  s3_region: "auto",
  s3_bucket: "",
  s3_access_key_id: "",
  s3_prefix: "yomiri-sync",
  s3_force_path_style: true,
  local_folder_path: "",
  smtp_email: "",
  needs_reauth: false,
  last_sync_at: null,
  last_sync_status: "",
  last_error: null,
};

export const DEFAULT_TEXT_COLOR: TextColorConfig = {
  enabled: false,
  quoted: true,
  bracketed: true,
  punctuation: false,
  symbol: false,
  number: true,
  latin: false,
  word_groups: [],
};

export const DEFAULT_TYPOGRAPHY: ReaderTypography = {
  font_family: "Literata, Georgia, Cambria, serif",
  sub_font_family: "",
  font_size_px: 19,
  line_height: 1.8,
  letter_spacing_px: 0,
  paragraph_spacing_px: 16,
  margin_horizontal_px: 72,
  margin_vertical_px: 44,
  page_gap_px: 56,
  text_align: "justify",
  view_mode: "single",
  direction: "ltr",
  paragraph_indent: false,
  bold_text: false,
  italic_text: false,
  preset_theme: "",
  custom_bg_hex: "",
  custom_fg_hex: "",
  brightness: 1.0,
  bionic_reading: false,
  reading_ruler: false,
  reading_ruler_mode: "stepped",
  reading_ruler_opacity: 0.45,
  paragraph_focus: false,
  paragraph_focus_zen_card: false,
  rsvp_wpm: 320,
  auto_scroll_speed: 42,
  zh_convert: "none",
  text_color: DEFAULT_TEXT_COLOR,
  select_action: "popover",
  page_turn_mode: "curl",
  paper_texture: false,
  page_turn_sound: true,
  page_turn_sound_volume: 0.55,
};

export const DEFAULT_USER_SETTINGS: UserSettings = {
  theme: "obsidian_dark",
  locale: "id",
  typography: DEFAULT_TYPOGRAPHY,
  auto_sync_enabled: true,
  auto_snapshot_limit: 30,
  sidebar_collapsed: false,
  daily_goal_minutes: 30,
  custom_app_css: "",
  custom_book_css: "",
  note_tags: ["Penting", "Kutipan", "Ide", "Riset"],
  web_search_url: "https://www.google.com/search?q={query}",
  kindle_email: "",
  shortcuts: {},
  auto_check_updates: true,
  update_channel: "stable",
  skipped_update_version: "",
  update_repo: "harycp/yomiri",
  updated_at: new Date().toISOString(),
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function buildYomiriUrl(protocolOrigin: string, path: string): string {
  const origin = protocolOrigin.replace(/\/+$/, "");
  const cleanPath = path.replace(/^\/+/, "");
  return `${origin}/${cleanPath}`;
}

export async function getAppInfo(): Promise<AppInfo> {
  if (!isTauriRuntime()) {
    return {
      name: "Yomiri",
      version: appVersion,
      platform: "browser-preview",
      vault_path: "~/yomiri/vault (preview)",
      protocol_origin: "http://yomiri.localhost",
      engine: "Rust + Tauri v2 + SQLite FTS5",
    };
  }
  return invoke<AppInfo>("get_app_info");
}

export async function listBooks(includeDeleted = false): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("list_books", { includeDeleted });
}

export async function listDeletedBooks(): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("list_deleted_books");
}

export async function searchBooks(query: string): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("search_books", { query });
}

export async function pickAndImportBooks(): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("pick_and_import_books");
}

export async function importBookPaths(paths: string[]): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("import_book_paths", { paths });
}

export async function openBook(bookId: string): Promise<OpenedBookSession> {
  return invoke<OpenedBookSession>("open_book", { bookId });
}

export async function closeBook(bookId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("close_book", { bookId });
}

export async function getBookSection(
  bookId: string,
  sectionIndex: number,
): Promise<SectionPayload> {
  return invoke<SectionPayload>("get_book_section", { bookId, sectionIndex });
}

export async function searchInBook(
  bookId: string,
  query: string,
  maxResults = 80,
): Promise<BookSearchMatch[]> {
  if (!isTauriRuntime()) return [];
  return invoke<BookSearchMatch[]>("search_in_book", {
    bookId,
    query,
    maxResults,
  });
}

export async function saveBookCover(
  bookId: string,
  dataUrl: string,
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string>("save_book_cover", { bookId, dataUrl });
}

export async function toggleBookFavorite(
  bookId: string,
  isFavorite: boolean,
): Promise<Book> {
  return invoke<Book>("toggle_book_favorite", { bookId, isFavorite });
}

export async function toggleBookPinned(
  bookId: string,
  isPinned: boolean,
): Promise<Book> {
  return invoke<Book>("toggle_book_pinned", { bookId, isPinned });
}

export async function deleteBook(
  bookId: string,
  permanent = false,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_book", { bookId, permanent });
}

export async function restoreBook(bookId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("restore_book", { bookId });
}

export async function listShelves(): Promise<Shelf[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Shelf[]>("list_shelves");
}

export async function createShelf(name: string): Promise<Shelf> {
  return invoke<Shelf>("create_shelf", { name });
}

export async function deleteShelf(shelfId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_shelf", { shelfId });
}

export async function assignBookToShelf(
  shelfId: string,
  bookId: string,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("assign_book_to_shelf", { shelfId, bookId });
}

export async function removeBookFromShelf(
  shelfId: string,
  bookId: string,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("remove_book_from_shelf", { shelfId, bookId });
}

export async function listShelfBooks(shelfId: string): Promise<Book[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Book[]>("list_shelf_books", { shelfId });
}

export async function listAllProgress(): Promise<ReadingProgress[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ReadingProgress[]>("list_all_progress");
}

export async function saveReadingProgress(
  progress: ReadingProgress,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("save_reading_progress", { progress });
}

export async function getSettings(): Promise<UserSettings> {
  if (!isTauriRuntime()) return DEFAULT_USER_SETTINGS;
  const loaded = await invoke<UserSettings>("get_settings");
  return {
    ...DEFAULT_USER_SETTINGS,
    ...loaded,
    typography: {
      ...DEFAULT_TYPOGRAPHY,
      ...(loaded.typography ?? {}),
      text_color: {
        ...DEFAULT_TEXT_COLOR,
        ...(loaded.typography?.text_color ?? {}),
      },
    },
  };
}

export async function saveSettings(settings: UserSettings): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("save_settings", { settings });
}

export async function listFreeAiPresets(): Promise<AiProviderPreset[]> {
  if (!isTauriRuntime()) {
    return [
      {
        id: "gemini",
        display_name: "Google Gemini (OpenAI Compat)",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_model: "gemini-2.5-flash",
        free_tier_note: "Free tier via Google AI Studio",
      },
      {
        id: "groq",
        display_name: "Groq Cloud",
        base_url: "https://api.groq.com/openai/v1",
        default_model: "llama-3.3-70b-versatile",
        free_tier_note: "Free tier ultra-cepat",
      },
      {
        id: "ollama",
        display_name: "Ollama (Local Offline)",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "qwen2.5:7b",
        free_tier_note: "100% lokal & privat",
      },
    ];
  }
  return invoke<AiProviderPreset[]>("list_free_ai_presets");
}

// =============================================================================
// Phase 2 IPC Wrappers
// =============================================================================

export async function listNotes(filter?: NoteFilter): Promise<Note[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Note[]>("list_notes", { filter: filter ?? null });
}

export async function upsertNote(note: Note): Promise<Note> {
  if (!isTauriRuntime()) {
    return { ...note, id: note.id || crypto.randomUUID() };
  }
  return invoke<Note>("upsert_note", { note });
}

export async function deleteNote(noteId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_note", { noteId });
}

export async function listNoteTags(): Promise<string[]> {
  if (!isTauriRuntime()) return DEFAULT_USER_SETTINGS.note_tags;
  return invoke<string[]>("list_note_tags");
}

export async function renderNotePreview(
  content: string,
  format: NoteContentFormat,
): Promise<string> {
  if (!isTauriRuntime()) {
    return content
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/\n/g, "<br />");
  }
  return invoke<string>("render_note_preview", { content, format });
}

export async function listBookmarks(
  bookId?: string | null,
): Promise<Bookmark[]> {
  if (!isTauriRuntime()) return [];
  return invoke<Bookmark[]>("list_bookmarks", { bookId: bookId ?? null });
}

export async function createBookmark(bookmark: Bookmark): Promise<Bookmark> {
  if (!isTauriRuntime()) {
    return { ...bookmark, id: bookmark.id || crypto.randomUUID() };
  }
  return invoke<Bookmark>("create_bookmark", { bookmark });
}

export async function deleteBookmark(bookmarkId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_bookmark", { bookmarkId });
}

export async function getPdfInkPage(
  bookId: string,
  pageIndex: number,
): Promise<PdfInkPage> {
  if (!isTauriRuntime()) {
    return { book_id: bookId, page_index: pageIndex, items: [] };
  }
  return invoke<PdfInkPage>("get_pdf_ink_page", { bookId, pageIndex });
}

export async function savePdfInkPage(page: PdfInkPage): Promise<PdfInkPage> {
  if (!isTauriRuntime()) return page;
  return invoke<PdfInkPage>("save_pdf_ink_page", { page });
}

export async function clearPdfInkPage(
  bookId: string,
  pageIndex: number,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("clear_pdf_ink_page", { bookId, pageIndex });
}

export async function getBookStyleOverride(
  bookId: string,
): Promise<BookStyleOverride | null> {
  if (!isTauriRuntime()) return null;
  return invoke<BookStyleOverride | null>("get_book_style_override", {
    bookId,
  });
}

export async function saveBookStyleOverride(
  overrideCfg: BookStyleOverride,
): Promise<BookStyleOverride> {
  if (!isTauriRuntime()) return overrideCfg;
  return invoke<BookStyleOverride>("save_book_style_override", { overrideCfg });
}

export async function deleteBookStyleOverride(bookId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_book_style_override", { bookId });
}

export async function listTextRules(
  bookId?: string | null,
): Promise<TextRule[]> {
  if (!isTauriRuntime()) return [];
  return invoke<TextRule[]>("list_text_rules", { bookId: bookId ?? null });
}

export async function upsertTextRule(rule: TextRule): Promise<TextRule> {
  if (!isTauriRuntime()) {
    return { ...rule, id: rule.id || crypto.randomUUID() };
  }
  return invoke<TextRule>("upsert_text_rule", { rule });
}

export async function deleteTextRule(ruleId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_text_rule", { ruleId });
}

export async function listCustomFonts(): Promise<CustomFont[]> {
  if (!isTauriRuntime()) return [];
  return invoke<CustomFont[]>("list_custom_fonts");
}

export async function pickAndImportFont(): Promise<CustomFont | null> {
  if (!isTauriRuntime()) return null;
  return invoke<CustomFont | null>("pick_and_import_font");
}

export async function deleteCustomFont(fontId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_custom_font", { fontId });
}

export async function recordReadingHeartbeat(
  bookId: string,
  dateYmd: string,
  deltaSeconds: number,
  deviceId = "desktop",
): Promise<number> {
  if (!isTauriRuntime() || deltaSeconds <= 0) return 0;
  return invoke<number>("record_reading_heartbeat", {
    bookId,
    dateYmd,
    deltaSeconds,
    deviceId,
  });
}

export async function getReadingStats(
  todayYmd: string,
  rangeDays = 30,
  bookId?: string | null,
  customStartYmd?: string | null,
  customEndYmd?: string | null,
): Promise<ReadingStatsSummary> {
  if (!isTauriRuntime()) {
    return {
      books_finished: 0,
      books_in_progress: 0,
      books_total: 0,
      total_seconds: 0,
      today_seconds: 0,
      last_7_days_seconds: 0,
      current_streak_days: 0,
      longest_streak_days: 0,
      active_days: 0,
      daily_average_seconds: 0,
      total_notes: 0,
      total_highlights: 0,
      total_bookmarks: 0,
      bucket_granularity: "daily",
      chart_points: [],
      heatmap: [],
      top_books: [],
    };
  }
  return invoke<ReadingStatsSummary>("get_reading_stats", {
    todayYmd,
    rangeDays,
    bookId: bookId ?? null,
    customStartYmd: customStartYmd ?? null,
    customEndYmd: customEndYmd ?? null,
  });
}

export async function markBookStatus(
  bookId: string,
  status: "unread" | "finished",
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("mark_book_status", { bookId, status });
}

export async function exportAnnotations(
  format: "md" | "csv" | "json" | "txt" | "html" | "pdf",
  bookId?: string | null,
  bundleZip = false,
): Promise<number | null> {
  if (!isTauriRuntime()) return null;
  return invoke<number | null>("export_annotations", {
    bookId: bookId ?? null,
    format,
    bundleZip,
  });
}

export async function pickAndImportAnnotations(): Promise<ImportReport | null> {
  if (!isTauriRuntime()) return null;
  return invoke<ImportReport | null>("pick_and_import_annotations");
}

export async function saveBinaryExport(
  defaultName: string,
  extension: string,
  dataBase64: string,
): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("save_binary_export", {
    defaultName,
    extension,
    dataBase64,
  });
}

export async function exportBookHdz(bookId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("export_book_hdz", { bookId });
}

export async function pickAndInspectHdz(): Promise<HdzInspectReport | null> {
  if (!isTauriRuntime()) return null;
  return invoke<HdzInspectReport | null>("pick_and_inspect_hdz");
}

export async function inspectBookHdzPath(
  sourcePath: string,
): Promise<HdzInspectReport> {
  return invoke<HdzInspectReport>("inspect_book_hdz_path", { sourcePath });
}

export async function importBookHdzPath(
  sourcePath: string,
  conflictPolicy: "merge" | "skip" = "merge",
): Promise<ImportReport> {
  return invoke<ImportReport>("import_book_hdz_path", {
    sourcePath,
    conflictPolicy,
  });
}

export async function pickAndImportHdz(
  conflictPolicy: "merge" | "skip" = "merge",
): Promise<ImportReport | null> {
  if (!isTauriRuntime()) return null;
  return invoke<ImportReport | null>("pick_and_import_hdz", { conflictPolicy });
}

export async function listSnapshots(): Promise<SnapshotInfo[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SnapshotInfo[]>("list_snapshots");
}

export async function createSnapshot(): Promise<SnapshotInfo | null> {
  if (!isTauriRuntime()) return null;
  return invoke<SnapshotInfo>("create_snapshot");
}

export async function restoreSnapshot(fileName: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("restore_snapshot", { fileName });
}

export async function deleteSnapshot(fileName: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_snapshot", { fileName });
}

export async function exportFullBackup(): Promise<number | null> {
  if (!isTauriRuntime()) return null;
  return invoke<number | null>("export_full_backup");
}

export async function pickAndRestoreFullBackup(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("pick_and_restore_full_backup");
}

export async function readBookRawBytes(bookId: string): Promise<Uint8Array> {
  const data = await invoke<ArrayBuffer | number[]>("read_book_raw_bytes", {
    bookId,
  });
  return new Uint8Array(data);
}

// =============================================================================
// Phase 3 IPC Wrappers: Auth/OTP, Devices, Multi-Cloud Sync, Metadata & Kindle
// =============================================================================

export async function getAuthStatus(): Promise<AuthSessionStatus> {
  if (!isTauriRuntime()) {
    return {
      authenticated: false,
      needsReauth: false,
      user: null,
      deviceId: "browser-preview",
      gatewayUrl: DEFAULT_SYNC_CONFIG.gateway_url,
    };
  }
  return invoke<AuthSessionStatus>("get_auth_status");
}

export async function authRegister(
  email: string,
  password: string,
  displayName?: string | null,
): Promise<AuthSessionStatus> {
  return invoke<AuthSessionStatus>("auth_register", {
    email,
    password,
    displayName: displayName?.trim() || null,
  });
}

export async function authLogin(
  email: string,
  password: string,
): Promise<AuthSessionStatus> {
  return invoke<AuthSessionStatus>("auth_login", { email, password });
}

export async function authSendOtp(
  email: string,
  purpose: "verify_email" | "login_otp" | "reset_password",
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("auth_send_otp", { email, purpose });
}

export async function authVerifyOtp(
  email: string,
  purpose: "verify_email" | "login_otp" | "reset_password",
  code: string,
): Promise<AuthSessionStatus> {
  return invoke<AuthSessionStatus>("auth_verify_otp", {
    email,
    purpose,
    code,
  });
}

export async function authResetPassword(
  email: string,
  code: string,
  newPassword: string,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("auth_reset_password", { email, code, newPassword });
}

export async function authLogout(): Promise<AuthSessionStatus> {
  if (!isTauriRuntime()) {
    return {
      authenticated: false,
      needsReauth: false,
      user: null,
      deviceId: "browser-preview",
      gatewayUrl: DEFAULT_SYNC_CONFIG.gateway_url,
    };
  }
  return invoke<AuthSessionStatus>("auth_logout");
}

export async function handleAuthCallback(
  rawUrl: string,
): Promise<AuthSessionStatus> {
  return invoke<AuthSessionStatus>("handle_auth_callback", { rawUrl });
}

export async function listDevices(): Promise<UserDevice[]> {
  if (!isTauriRuntime()) return [];
  return invoke<UserDevice[]>("list_devices");
}

export async function revokeDevice(
  targetDeviceId: string,
): Promise<UserDevice[]> {
  if (!isTauriRuntime()) return [];
  return invoke<UserDevice[]>("revoke_device", { targetDeviceId });
}

export async function getSyncConfig(): Promise<SyncConfigView> {
  if (!isTauriRuntime()) {
    return {
      config: DEFAULT_SYNC_CONFIG,
      device_id: "browser-preview",
      has_webdav_password: false,
      has_s3_secret_key: false,
      has_smtp_password: false,
    };
  }
  return invoke<SyncConfigView>("get_sync_config");
}

export async function saveSyncConfig(
  config: SyncConfig,
  secrets?: {
    webdavPassword?: string | null;
    s3SecretKey?: string | null;
    smtpAppPassword?: string | null;
  },
): Promise<SyncConfigView> {
  if (!isTauriRuntime()) {
    return {
      config,
      device_id: "browser-preview",
      has_webdav_password: Boolean(secrets?.webdavPassword),
      has_s3_secret_key: Boolean(secrets?.s3SecretKey),
      has_smtp_password: Boolean(secrets?.smtpAppPassword),
    };
  }
  return invoke<SyncConfigView>("save_sync_config", {
    config,
    webdavPassword: secrets?.webdavPassword ?? null,
    s3SecretKey: secrets?.s3SecretKey ?? null,
    smtpAppPassword: secrets?.smtpAppPassword ?? null,
  });
}

export async function pickSyncFolder(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_sync_folder");
}

export async function testSyncConnection(): Promise<ConnectionTestResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      provider: "none",
      latency_ms: 0,
      message: "Mode pratinjau peramban tidak menjalankan uji koneksi native.",
    };
  }
  return invoke<ConnectionTestResult>("test_sync_connection");
}

export async function syncNow(): Promise<SyncReport> {
  if (!isTauriRuntime()) {
    return {
      pushed_records: 0,
      pulled_records: 0,
      conflicts_resolved: 0,
      uploaded_files: 0,
      downloaded_files: 0,
      synced_at: null,
      status_message: "Sinkronisasi tidak tersedia di pratinjau peramban.",
    };
  }
  return invoke<SyncReport>("sync_now");
}

export async function resetSyncState(): Promise<SyncConfigView> {
  return invoke<SyncConfigView>("reset_sync_state");
}

export async function updateBookDetails(
  patch: BookDetailsPatch,
): Promise<Book> {
  return invoke<Book>("update_book_details", { patch });
}

export async function lookupBookMetadata(
  query: MetadataSearchQuery,
): Promise<MetadataCandidate[]> {
  if (!isTauriRuntime()) return [];
  return invoke<MetadataCandidate[]>("lookup_book_metadata", { query });
}

export async function applyBookMetadata(
  patch: BookDetailsPatch,
): Promise<Book> {
  return invoke<Book>("apply_book_metadata", { patch });
}

export async function sendToKindle(
  payload: SendToKindlePayload,
  saveDefaultEmail = true,
): Promise<SendToKindleResult> {
  return invoke<SendToKindleResult>("send_to_kindle", {
    payload,
    saveDefaultEmail,
  });
}

export async function onSyncUpdated(
  handler: (payload: SyncEventPayload) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<SyncEventPayload>("yomiri://sync-updated", (event) => {
    handler(event.payload);
  });
}

export async function onAuthUpdated(
  handler: (payload: AuthSessionStatus) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<AuthSessionStatus>("yomiri://auth-updated", (event) => {
    handler(event.payload);
  });
}

// =============================================================================
// Phase 4 IPC Wrappers: Fixed-Layout Page Metadata & Native Local Offline OCR
// =============================================================================

export async function getFixedPageMeta(
  bookId: string,
  pageIndex: number,
): Promise<FixedPageMeta> {
  if (!isTauriRuntime()) {
    return { pageIndex, width: null, height: null, notes: null, textOverlay: [] };
  }
  return invoke<FixedPageMeta>("get_fixed_page_meta", { bookId, pageIndex });
}

export async function getOcrCapabilities(): Promise<OcrCapabilities> {
  if (!isTauriRuntime()) {
    return { engines: [], defaultEngine: null, defaultLang: "auto" };
  }
  return invoke<OcrCapabilities>("get_ocr_capabilities");
}

export async function getOcrPage(
  bookId: string,
  pageIndex: number,
): Promise<OcrPageResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<OcrPageResult | null>("get_ocr_page", { bookId, pageIndex });
}

export async function listOcrBookPages(bookId: string): Promise<number[]> {
  if (!isTauriRuntime()) return [];
  return invoke<number[]>("list_ocr_book_pages", { bookId });
}

export async function ocrPdfPageBytes(
  bookId: string,
  pageIndex: number,
  pngBytes: Uint8Array,
  engine?: string | null,
  lang?: string | null,
): Promise<OcrPageResult> {
  const headers: Record<string, string> = {
    "x-book-id": bookId,
    "x-page-index": String(pageIndex),
  };
  if (engine) headers["x-ocr-engine"] = engine;
  if (lang) headers["x-ocr-lang"] = lang;
  return invoke<OcrPageResult>("ocr_pdf_page_bytes", pngBytes, { headers });
}

export async function ocrBookPage(
  bookId: string,
  pageIndex: number,
  engine?: string | null,
  lang?: string | null,
): Promise<OcrPageResult> {
  return invoke<OcrPageResult>("ocr_book_page", {
    bookId,
    pageIndex,
    engine: engine ?? null,
    lang: lang ?? null,
  });
}

export async function clearBookOcrCache(bookId: string): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>("clear_book_ocr_cache", { bookId });
}

// =============================================================================
// Phase 5 IPC Wrappers: Local Dictionaries, Vocabulary, OPDS Catalogs,
// KOReader Sync, Obsidian / Anki Export, App Lock & Updates
// =============================================================================

export async function listLocalDictionaries(): Promise<LocalDictionary[]> {
  if (!isTauriRuntime()) return [];
  return invoke<LocalDictionary[]>("list_local_dictionaries");
}

export async function pickAndImportDictionary(): Promise<LocalDictionary | null> {
  if (!isTauriRuntime()) return null;
  return invoke<LocalDictionary | null>("pick_and_import_dictionary");
}

export async function toggleLocalDictionary(
  dictId: string,
  enabled: boolean,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("toggle_local_dictionary", { dictId, enabled });
}

export async function deleteLocalDictionary(dictId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_local_dictionary", { dictId });
}

export async function lookupDictionaryWord(
  query: string,
): Promise<DictionaryLookupResult> {
  if (!isTauriRuntime()) {
    return { query, entries: [], suggestions: [] };
  }
  return invoke<DictionaryLookupResult>("lookup_dictionary_word", { query });
}

export async function listVocabWords(
  query?: VocabQuery,
): Promise<VocabWordWithBook[]> {
  if (!isTauriRuntime()) return [];
  return invoke<VocabWordWithBook[]>("list_vocab_words", {
    query: query ?? null,
  });
}

export async function upsertVocabWord(params: {
  id?: string | null;
  bookId: string;
  word: string;
  sentence?: string | null;
  definition?: string | null;
  chapterTitle?: string | null;
}): Promise<VocabWord> {
  return invoke<VocabWord>("upsert_vocab_word", {
    id: params.id ?? null,
    bookId: params.bookId,
    word: params.word,
    sentence: params.sentence ?? null,
    definition: params.definition ?? null,
    chapterTitle: params.chapterTitle ?? null,
  });
}

export async function deleteVocabWord(vocabId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_vocab_word", { vocabId });
}

export async function listOpdsCatalogs(): Promise<OpdsCatalogView[]> {
  if (!isTauriRuntime()) return [];
  return invoke<OpdsCatalogView[]>("list_opds_catalogs");
}

export async function saveOpdsCatalog(params: {
  id?: string | null;
  name: string;
  url: string;
  username: string;
  password?: string | null;
  allowLocalNetwork: boolean;
}): Promise<OpdsCatalogView> {
  return invoke<OpdsCatalogView>("save_opds_catalog", {
    id: params.id ?? null,
    name: params.name,
    url: params.url,
    username: params.username,
    password: params.password ?? null,
    allowLocalNetwork: params.allowLocalNetwork,
  });
}

export async function deleteOpdsCatalog(catalogId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_opds_catalog", { catalogId });
}

export async function browseOpdsFeed(
  catalogId: string,
  feedUrl?: string | null,
): Promise<OpdsFeed> {
  return invoke<OpdsFeed>("browse_opds_feed", {
    catalogId,
    feedUrl: feedUrl ?? null,
  });
}

export async function searchOpdsCatalog(
  catalogId: string,
  searchUrl: string,
  query: string,
): Promise<OpdsFeed> {
  return invoke<OpdsFeed>("search_opds_catalog", {
    catalogId,
    searchUrl,
    query,
  });
}

export async function downloadOpdsBook(
  catalogId: string,
  acquisitionUrl: string,
  titleHint: string,
  formatExt?: string | null,
): Promise<Book> {
  return invoke<Book>("download_opds_book", {
    catalogId,
    acquisitionUrl,
    titleHint,
    formatExt: formatExt ?? null,
  });
}

export async function getKoreaderConfig(): Promise<KoreaderConfigView> {
  if (!isTauriRuntime()) {
    return {
      enabled: false,
      server_url: "https://sync.koreader.rocks",
      username: "",
      auto_sync: false,
      last_synced_at: null,
      has_password: false,
    };
  }
  return invoke<KoreaderConfigView>("get_koreader_config");
}

export async function saveKoreaderConfig(
  config: KoreaderConfig,
  password?: string | null,
): Promise<KoreaderConfigView> {
  return invoke<KoreaderConfigView>("save_koreader_config", {
    config,
    password: password ?? null,
  });
}

export async function registerKoreaderAccount(
  serverUrl: string,
  username: string,
  password: string,
): Promise<KoreaderConfigView> {
  return invoke<KoreaderConfigView>("register_koreader_account", {
    serverUrl,
    username,
    password,
  });
}

export async function testKoreaderConnection(): Promise<void> {
  await invoke<void>("test_koreader_connection");
}

export async function syncKoreaderProgress(
  bookId?: string | null,
): Promise<KoreaderSyncReport> {
  return invoke<KoreaderSyncReport>("sync_koreader_progress", {
    bookId: bookId ?? null,
  });
}

export async function getIntegrationsConfig(): Promise<IntegrationsConfigView> {
  if (!isTauriRuntime()) {
    return {
      obsidian_enabled: false,
      obsidian_folder: "",
      obsidian_auto_sync: false,
      obsidian_include_frontmatter: true,
      anki_enabled: false,
      anki_url: "http://127.0.0.1:8765",
      anki_deck_name: "Yomiri Catatan",
      anki_vocab_deck_name: "Yomiri Kosakata",
      has_anki_api_key: false,
    };
  }
  return invoke<IntegrationsConfigView>("get_integrations_config");
}

export async function saveIntegrationsConfig(
  config: IntegrationsConfig,
  ankiApiKey?: string | null,
): Promise<IntegrationsConfigView> {
  return invoke<IntegrationsConfigView>("save_integrations_config", {
    config,
    ankiApiKey: ankiApiKey ?? null,
  });
}

export async function pickObsidianFolder(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_obsidian_folder");
}

export async function syncObsidianNow(
  bookId?: string | null,
): Promise<ObsidianExportReport> {
  return invoke<ObsidianExportReport>("sync_obsidian_now", {
    bookId: bookId ?? null,
  });
}

export async function testAnkiConnection(): Promise<string[]> {
  return invoke<string[]>("test_anki_connection");
}

export async function exportNotesToAnki(
  bookId?: string | null,
  noteId?: string | null,
): Promise<AnkiExportReport> {
  return invoke<AnkiExportReport>("export_notes_to_anki", {
    bookId: bookId ?? null,
    noteId: noteId ?? null,
  });
}

export async function exportVocabToAnki(
  bookId?: string | null,
): Promise<AnkiExportReport> {
  return invoke<AnkiExportReport>("export_vocab_to_anki", {
    bookId: bookId ?? null,
  });
}

export async function getAppLockStatus(): Promise<AppLockStatus> {
  if (!isTauriRuntime()) {
    return {
      enabled: false,
      mode: "pin",
      lock_on_startup: true,
      idle_timeout_minutes: 0,
      has_secret: false,
    };
  }
  return invoke<AppLockStatus>("get_app_lock_status");
}

export async function configureAppLock(params: {
  mode: AppLockMode;
  newSecret?: string | null;
  currentSecret?: string | null;
  lockOnStartup: boolean;
  idleTimeoutMinutes: number;
}): Promise<AppLockStatus> {
  return invoke<AppLockStatus>("configure_app_lock", {
    mode: params.mode,
    newSecret: params.newSecret ?? null,
    currentSecret: params.currentSecret ?? null,
    lockOnStartup: params.lockOnStartup,
    idleTimeoutMinutes: params.idleTimeoutMinutes,
  });
}

export async function verifyAppLockSecret(secret: string): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return invoke<boolean>("verify_app_lock_secret", { secret });
}

export async function disableAppLock(
  currentSecret: string,
): Promise<AppLockStatus> {
  return invoke<AppLockStatus>("disable_app_lock", { currentSecret });
}

export async function checkAppUpdates(
  includePrerelease?: boolean | null,
): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>("check_app_updates", {
    includePrerelease: includePrerelease ?? null,
  });
}

export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!trimmed.startsWith("https://") && !trimmed.startsWith("http://")) {
    throw new Error("Tautan tidak valid.");
  }
  if (!isTauriRuntime()) {
    window.open(trimmed, "_blank", "noopener,noreferrer");
    return;
  }
  await invoke<void>("plugin:opener|open_url", { url: trimmed, with: null });
}

export interface SystemVoiceInfo {
  id: string;
  name: string;
  lang: string;
  gender: string;
  is_default: boolean;
}

export async function listSystemSpeechVoices(): Promise<SystemVoiceInfo[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SystemVoiceInfo[]>("list_system_speech_voices");
}

export async function synthesizeSystemSpeech(
  text: string,
  voiceId: string | null,
  rate: number,
): Promise<Uint8Array> {
  const raw = await invoke<ArrayBuffer | Uint8Array | number[]>(
    "synthesize_system_speech",
    { text, voiceId, rate },
  );
  if (raw instanceof Uint8Array) return raw;
  if (raw instanceof ArrayBuffer) return new Uint8Array(raw);
  return new Uint8Array(raw);
}

export async function openOsSpeechSettings(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("open_os_speech_settings");
}
