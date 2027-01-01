import {previewStudy,type StudyRequest,type Batch,type Review,type ReaderPackage,type IndexUsage,type ModelInfo} from "./readerStudy";
import { tr } from "./i18n";
import { version as appVersion } from "../../package.json";
import { Channel, invoke as nativeInvoke } from "@tauri-apps/api/core";
import { librarySession } from "./librarySession";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

const invoke: typeof nativeInvoke = <T>(...args: Parameters<typeof nativeInvoke>) =>
  librarySession.command(() => nativeInvoke<T>(...args));

export type AppTheme = "obsidian_dark" | "paper_light" | "warm_sepia";
export type ReaderViewMode = "single" | "double" | "scroll";
export type WritingDirection = "ltr" | "rtl" | "verticalrl";
export type HighlightStyle =
  | "background"
  | "underline"
  | "strikethrough"
  | "wavy";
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

export interface ReadingCycle {
  id: string;
  book_id: string;
  started_at: string | null;
  finished_at: string | null;
  furthest_percentage: number;
  updated_at: string;
}

export interface ReadingProgress {
  cycle?: ReadingCycle | null;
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
  reading_pace?: number | null;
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
  reader_options?: import("./readerProfiles").ReaderOptions;
  page_turn_mode?: import("./readerProfiles").Motion;
  paper_texture?: boolean;
  page_turn_sound?: boolean;
  page_turn_sound_volume?: number;
}

export interface BookStyleOverride {
  book_id: string;
  enabled: boolean;
  style_patch: Partial<ReaderTypography> & { pdf_adaptive?: boolean };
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
  show_continue_reading: boolean;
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
  bytes?:number|null;
  access:"page"|"download"|"borrow"|"sample"|"unknown";
  token:string;
  href: string;
  rel: string;
  mime_type: string;
  title?: string | null;
  format_ext?: string | null;
}

export interface OpdsEntry {
  discovery: {
    translator?: string | null;
    rights?: string | null;
    identifier?: string | null;
    key: string;
    group: string;
    token: string;
    page: string | null;
    local: string[];
    possible: string[];
  };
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
  downloads: string[];
  download_sizes: Record<string, number>;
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

export interface ReadingGoals {
  weekly_minutes: number;
  weekly_days: number;
  monthly_books: number;
  yearly_books: number;
  challenge_start: string | null;
  challenge_days: number;
}

export interface GoalStatus {
  goals: ReadingGoals;
  today_seconds: number;
  week_seconds: number;
  week_days: number;
  month_finished: number;
  year_finished: number;
  challenge_count: number;
  challenge_end: string | null;
}

export interface JourneyEntry {
  at: string;
  kind: string;
  reading_seconds: number;
  listening_seconds: number;
  study_seconds: number;
  start_percentage: number | null;
  end_percentage: number | null;
}

export interface BookJourney {
  percentage: number;
  finished: boolean;
  first_day: string | null;
  last_day: string | null;
  total_seconds: number;
  session_count: number;
  notes: number;
  highlights: number;
  bookmarks: number;
  pace_per_hour: number | null;
  remaining_seconds: number | null;
  remaining_sessions: number | null;
  estimated_finish: string | null;
  due_day: string | null;
  daily_minutes: number | null;
  daily_pages: number | null;
  timeline: JourneyEntry[];
  has_more: boolean;
}

export interface ReadingStatsSummary {
  session_count: number;
  session_average_seconds: number;
  listening_seconds: number;
  study_seconds: number;
  previous_seconds: number;
  peak_hour: number | null;
  peak_weekday: number | null;
  formats: Record<string, number>;
  idle_book_id: string | null;
  idle_days: number;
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

// Personal storage and optional integrations
export type ConflictStrategy = "lastwritewins" | "preferlocal" | "prefercloud";
export type SyncProviderKind = "none" | "web_dav" | "s3_r2" | "local_folder";

export interface SyncConfig {
  provider: SyncProviderKind;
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

export type SendToKindleMode = "personal_smtp";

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
  conflict_strategy: "lastwritewins",
  auto_sync_on_startup: false,
  auto_sync_on_book_close: false,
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
  auto_sync_enabled: false,
  auto_snapshot_limit: 30,
  sidebar_collapsed: false,
  daily_goal_minutes: 30,
  show_continue_reading: true,
  custom_app_css: "",
  custom_book_css: "",
  note_tags: ["Penting", "Kutipan", "Ide", "Riset"],
  web_search_url: "https://www.google.com/search?q={query}",
  kindle_email: "",
  shortcuts: {},
  auto_check_updates: false,
  update_channel: "stable",
  skipped_update_version: "",
  update_repo: "harycp/yomiri",
  updated_at: new Date().toISOString(),
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function requireNativeService() {
  if (!isTauriRuntime())
    throw new Error(tr("Buka aplikasi Yomiri untuk mengakses layanan ini."));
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

export async function referenceBook(bookId:string):Promise<OpenedBookSession|null>{
  return isTauriRuntime() ? invoke("reference_book", {bookId}) : null;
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
): Promise<ReadingCycle | null> {
  if (!isTauriRuntime()) return progress.cycle ?? null;
  return invoke("save_reading_progress", { progress });
}

export type NoteDraft = Pick<Note, "note_content" | "content_format" | "highlight_style" | "color_hex" | "tags">;

export async function readNoteDraft(noteId: string): Promise<NoteDraft | null> {
  if (!isTauriRuntime()) return null;
  return invoke("read_note_draft", { noteId });
}

export async function writeNoteDraft(noteId: string, draft: NoteDraft | null) {
  if (isTauriRuntime()) await invoke<void>("write_note_draft", { noteId, draft });
}

export async function listResumePoints(bookId: string): Promise<ReadingProgress[]> {
  if (!isTauriRuntime()) return [];
  return invoke("list_resume_points", { bookId });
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

export interface ReadingActivity {
  id: string;
  book_id: string;
  date_ymd: string;
  started_at: string;
  updated_at: string;
  reading_ms: number;
  listening_ms: number;
  study_ms: number;
  start_percentage: number;
  end_percentage: number;
  layout?: string;
}

export async function recordReadingActivity(activity: ReadingActivity): Promise<void> {
  if (isTauriRuntime()) {
    const { layout, ...event } = activity;
    await invoke("record_reading_activity", { activity: event, layout });
  }
}

let previewGoals: ReadingGoals = {
  weekly_days: 0, weekly_minutes: 0, monthly_books: 0, yearly_books: 0,
  challenge_days: 0, challenge_start: null,
};
const previewDeadlines = new Map<string, string>();

export async function getReadingGoals(todayYmd: string): Promise<GoalStatus> {
  if (isTauriRuntime()) return invoke("get_reading_goals", { todayYmd });
  return { goals: previewGoals, today_seconds: 0, week_seconds: 0, week_days: 0,
    month_finished: 0, year_finished: 0, challenge_count: 0, challenge_end: null };
}

export async function saveReadingGoals(goals: ReadingGoals, dailyMinutes: number): Promise<void> {
  if (isTauriRuntime()) return invoke("save_reading_goals", { goals, dailyMinutes });
  previewGoals = goals;
}

export async function getBookJourney(bookId: string, todayYmd: string, offset: number): Promise<BookJourney> {
  if (isTauriRuntime()) return invoke("get_book_journey", { bookId, todayYmd, offset });
  return { percentage: 0, finished: false, first_day: null, last_day: null, total_seconds: 0,
    session_count: 0, notes: 0, highlights: 0, bookmarks: 0, pace_per_hour: null,
    remaining_seconds: null, remaining_sessions: null, estimated_finish: null,
    due_day: previewDeadlines.get(bookId) ?? null, daily_minutes: null, daily_pages: null,
    timeline: [], has_more: false };
}

export async function setBookDeadline(bookId: string, dueDay: string | null): Promise<void> {
  if (isTauriRuntime()) return invoke("set_book_deadline", { bookId, dueDay });
  if (dueDay) previewDeadlines.set(bookId, dueDay);
  else previewDeadlines.delete(bookId);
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
      session_count: 0,
      session_average_seconds: 0,
      listening_seconds: 0,
      study_seconds: 0,
      previous_seconds: 0,
      peak_hour: null,
      peak_weekday: null,
      formats: {},
      idle_book_id: null,
      idle_days: 0,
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
  status: "unread" | "finished" | "reread",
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

// The restore command itself is the only operation allowed while the library
// is sealed. Keep both recovery paths behind the same UI write barrier.
export async function replaceLibrary(
  fileName: string | null,
  canStart: () => boolean,
  save: () => Promise<void>,
  reload: () => void,
) {
  if (!isTauriRuntime()) return "cancelled" as const;
  return librarySession.restore(canStart, save, async () => {
    if (fileName === null) return nativeInvoke<boolean>("pick_and_restore_full_backup");
    await nativeInvoke<void>("restore_snapshot", { fileName });
    return true;
  }, reload);
}

export async function deleteSnapshot(fileName: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("delete_snapshot", { fileName });
}

export async function exportFullBackup(): Promise<number | null> {
  if (!isTauriRuntime()) return null;
  return invoke<number | null>("export_full_backup");
}

export async function readBookRawBytes(bookId: string): Promise<Uint8Array> {
  const data = await invoke<ArrayBuffer | number[]>("read_book_raw_bytes", {
    bookId,
  });
  return new Uint8Array(data);
}

// =============================================================================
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
      message: tr(
        "Mode pratinjau peramban tidak menjalankan uji koneksi native.",
      ),
    };
  }
  if (["web_dav", "s3_r2"].includes((await getSyncConfig()).config.provider))
    await requestAccess("sync");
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
      status_message: tr("Sinkronisasi tidak tersedia di pratinjau peramban."),
    };
  }
  if (["web_dav", "s3_r2"].includes((await getSyncConfig()).config.provider))
    await requestAccess("sync");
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
  requireNativeService();
  return invoke<Book>("apply_book_metadata", { patch });
}

export async function sendToKindle(
  payload: SendToKindlePayload,
  saveDefaultEmail = true,
): Promise<SendToKindleResult> {
  await requestAccess("mail");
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

// =============================================================================
// Phase 4 IPC Wrappers: Fixed-Layout Page Metadata & Native Local Offline OCR
// =============================================================================

export async function getFixedPageMeta(
  bookId: string,
  pageIndex: number,
): Promise<FixedPageMeta> {
  if (!isTauriRuntime()) {
    return {
      pageIndex,
      width: null,
      height: null,
      notes: null,
      textOverlay: [],
    };
  }
  return invoke<FixedPageMeta>("get_fixed_page_meta", { bookId, pageIndex });
}

export async function getOcrCapabilities(): Promise<OcrCapabilities> {
  if (!isTauriRuntime()) {
    return { engines: [], defaultEngine: null, defaultLang: "auto" };
  }
  return invoke<OcrCapabilities>("get_ocr_capabilities");
}

export async function listOcrLanguages(): Promise<string[]> {
  return isTauriRuntime() ? invoke<string[]>("list_ocr_languages") : [];
}

export async function changeOcrLanguage(code:string, remove=false) {
  if (!isTauriRuntime()) return false;
  if(remove) {
    await invoke("remove_ocr_language",{code});
    const {forgetLanguage}=await import("./pdfOcr");
    forgetLanguage(code);
    return true;
  }
  return invoke<boolean>("install_ocr_language",{code});
}

export async function readOcrLanguage(code:string) {
  if(!isTauriRuntime()) throw new Error(tr("Dokumen PDF belum siap."));
  return new Uint8Array(await invoke<ArrayBuffer>("read_ocr_language",{code}));
}

export function ocrTextBytes(bookId:string) {
  return isTauriRuntime()? invoke<number>("ocr_text_bytes",{bookId}):Promise.resolve(0);
}

export async function correctOcrLine(page:OcrPageResult,lineIndex:number,text:string) {
  if(!isTauriRuntime()) throw new Error(tr("Koreksi belum tersimpan."));
  return invoke<OcrPageResult>("correct_ocr_line",{
    bookId:page.bookId,pageIndex:page.pageIndex,expected:page.updatedAt,lineIndex,text
  });
}

export async function getPdfOcrCapabilities(): Promise<OcrCapabilities> {
  const installed = await listOcrLanguages().catch(()=>[]);
  const caps = await getOcrCapabilities().catch(():OcrCapabilities=>({
    engines:[], defaultEngine:null, defaultLang:"auto",
  }));
  return {
    ...caps,
    defaultEngine: caps.defaultEngine || "local-pdf",
    engines: [
      ...caps.engines,
      {
        id: "local-pdf",
        label: tr("Bawaan Yomiri"),
        available: true,
        offline: true,
        languages: [
          { code: "ind", label: "Bahasa Indonesia" },
          { code: "eng", label: "English" },
          ...installed.map(code=>({code,label:code.toUpperCase()})),
        ],
      },
    ],
  };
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
  options?: import("./ocrPreparation").ScanOptions,
): Promise<OcrPageResult> {
  options?.signal?.throwIfAborted();
  const useBundled = async () => {
    const { recognizePdfImage } = await import("./pdfOcr");
    const language = engine==="local-pdf" && lang && /^[a-z]{3}$/.test(lang) ? lang : "ind+eng";
    const run = (data:Uint8Array) => recognizePdfImage(data,language,options?.signal);
    const {prepareScan}=await import("./ocrPreparation");
    const tsv = options && !options.clean && options.rotation==="0"
      ? await run(pngBytes)
      : await prepareScan(pngBytes,options??{clean:true,rotation:"auto"},run);
    options?.signal?.throwIfAborted();
    if (!isTauriRuntime()) throw new Error(tr("Dokumen PDF belum siap."));
    return invoke<OcrPageResult>("save_pdf_recognition", {
      bookId,
      pageIndex,
      lang: language,
      tsv,
      expected: options?.expected ?? null,
    });
  };
  const source = engine || (await getPdfOcrCapabilities()).defaultEngine;
  if (source === "local-pdf") return useBundled();
  const headers: Record<string, string> = {
    "x-book-id": bookId,
    "x-page-index": String(pageIndex),
  };
  options?.signal?.throwIfAborted();
  if (options?.expected) headers["x-ocr-expected"]=options.expected;
  if (engine) headers["x-ocr-engine"] = engine;
  if (lang) headers["x-ocr-lang"] = lang;
  try {
    const result = await invoke<OcrPageResult>("ocr_pdf_page_bytes", pngBytes, {
      headers,
    });
    if (!engine && !result.plainText.trim()) return useBundled();
    return result;
  } catch (error) {
    if (engine) throw error;
    return useBundled();
  }
}

export async function ocrBookPage(
  bookId: string,
  pageIndex: number,
  engine?: string | null,
  lang?: string | null,
  expected?:string,
): Promise<OcrPageResult> {
  return invoke<OcrPageResult>("ocr_book_page", {
    expected:expected??null,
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
  requireNativeService();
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
  requireNativeService();
  return invoke<OpdsFeed>("search_opds_catalog", {
    catalogId,
    searchUrl,
    query,
  });
}

export interface CatalogDownload {
  book_id: string;
  title: string;
  source: string;
  downloaded_at: string;
}
export async function catalogDownloadHistory(): Promise<CatalogDownload[]> {
  return isTauriRuntime() ? invoke("catalog_download_history") : [];
}
export async function clearCatalogDownloadHistory() {
  if (isTauriRuntime()) await invoke<void>("clear_catalog_download_history");
}

export async function downloadOpdsBook(
  token: string,
  onProgress: (value: [number, number | null]) => void,
): Promise<[Book, boolean]> {
  requireNativeService();
  const progress = new Channel<[number, number | null]>();
  progress.onmessage = onProgress;
  return invoke<[Book, boolean]>("download_opds_book", {
    token,
    progress,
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
  await requestAccess("progress");
  return invoke<KoreaderConfigView>("register_koreader_account", {
    serverUrl,
    username,
    password,
  });
}

export async function testKoreaderConnection(): Promise<void> {
  await requestAccess("progress");
  await invoke<void>("test_koreader_connection");
}

export async function syncKoreaderProgress(
  bookId?: string | null,
): Promise<KoreaderSyncReport> {
  await requestAccess("progress");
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
  await requestAccess("anki");
  return invoke<string[]>("test_anki_connection");
}

export async function exportNotesToAnki(
  bookId?: string | null,
  noteId?: string | null,
): Promise<AnkiExportReport> {
  await requestAccess("anki");
  return invoke<AnkiExportReport>("export_notes_to_anki", {
    bookId: bookId ?? null,
    noteId: noteId ?? null,
  });
}

export async function exportVocabToAnki(
  bookId?: string | null,
): Promise<AnkiExportReport> {
  await requestAccess("anki");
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
  if (!isTauriRuntime()) return false;
  return (await invoke<boolean>("verify_app_lock_secret", { secret })) === true;
}

export async function disableAppLock(
  currentSecret: string,
): Promise<AppLockStatus> {
  return invoke<AppLockStatus>("disable_app_lock", { currentSecret });
}

export async function checkAppUpdates(
  includePrerelease?: boolean | null,
): Promise<UpdateCheckResult> {
  requireNativeService();
  return invoke<UpdateCheckResult>("check_app_updates", {
    includePrerelease: includePrerelease ?? null,
  });
}

export const networkLabels = {
  catalog: [
    "Katalog buku",
    "Buka katalog, cari judul dan unduh buku dari penyedia pilihan Anda.",
  ],
  metadata: [
    "Metadata",
    "Kirim judul, penulis atau ISBN ke Open Library dan Google Books.",
  ],
  cover: [
    "Sampul",
    "Muat sampul otomatis saat menelusuri katalog dan hasil pencarian metadata.",
  ],
  sync: [
    "Sinkronisasi pribadi",
    "Kirim data pustaka dan berkas pilihan ke WebDAV atau S3 Anda.",
  ],
  mail: [
    "Kirim ke Kindle",
    "Kirim buku dan alamat tujuan melalui email pribadi.",
  ],
  progress: [
    "Progres membaca",
    "Hubungkan akun sinkronisasi progres eksternal.",
  ],
  anki: [
    "Anki",
    "Kirim catatan atau kosakata ke alamat AnkiConnect yang Anda atur.",
  ],
  web: [
    "Pencarian web",
    "Buka teks terpilih di mesin pencari melalui browser.",
  ],
  updates: ["Pembaruan", "Periksa rilis dan unduh installer dari GitHub."],
} as const;
export type NetworkFeature = keyof typeof networkLabels;

export async function networkPermissions(): Promise<NetworkFeature[]> {
  return isTauriRuntime() ? invoke("network_permissions") : [];
}
export async function setNetworkPermission(
  feature: NetworkFeature | null,
  enabled: boolean,
) {
  if (!isTauriRuntime()) return [];
  const result = await invoke<NetworkFeature[]>("set_network_permission", {
    feature,
    enabled,
  });
  window.dispatchEvent(new Event("yomiri-network"));
  return result;
}
async function requestAccess(feature: "sync" | "mail" | "progress" | "anki") {
  requireNativeService();
  if ((await networkPermissions()).includes(feature)) return;
  const [title, text] = networkLabels[feature].map((key) => tr(key));
  const answer = await invoke<string>("plugin:dialog|message", {
    title,
    message:
      text +
      tr(
        "\n\nIzinkan selama sesi ini? Anda dapat mencabut izin melalui Pengaturan.",
      ),
    buttons: "OkCancel",
  });
  if (answer !== "Ok") {
    throw new Error(tr("Akses dibatalkan."));
  }
  await setNetworkPermission(feature, true);
}

export async function openWebSearch(url: string) {
  requireNativeService();
  await invoke<void>("open_web_search", { url });
}

export interface UpdatePreferences {
  check_on_settings: boolean;
  download: boolean;
  wifi_only: boolean;
}

export interface UpdateContext {
  version: string;
  extension: string;
  books: string[];
  active_book: string | null;
  notes: string;
}

export async function updateContext(): Promise<UpdateContext | null> {
  return isTauriRuntime() ? invoke<UpdateContext>("update_context") : null;
}

export async function updatePreferences(
  value: UpdatePreferences | null = null,
): Promise<UpdatePreferences> {
  if (!isTauriRuntime())
    return (
      value ?? { check_on_settings: false, download: false, wifi_only: false }
    );
  return invoke<UpdatePreferences>("update_preferences", { value });
}

export async function stageUpdate(
  version: string,
  includePrerelease: boolean,
  wifiOnly: boolean,
  onProgress: (value: number) => void,
  signal: AbortSignal,
) {
  requireNativeService();
  const stop = await listen<number>("yomiri://stage-progress", (e) =>
    onProgress(e.payload),
  );
  try {
    if (signal.aborted) throw new Error("cancelled");
    await invoke<void>("stage_update", {
      version,
      includePrerelease,
      wifiOnly,
    });
  } finally {
    stop();
  }
}
export async function discardUpdate() {
  if (isTauriRuntime()) await invoke<void>("discard_update");
}
export async function installUpdate(
  version: string,
  books: string[],
  activeBook: string | null,
  notes: string,
) {
  requireNativeService();
  return invoke<"permission" | "ok">("install_update", {
    version,
    books,
    activeBook,
    notes,
  });
}

export async function downloadUpdate(
  version: string,
  extension: string,
  includePrerelease: boolean,
  onProgress: (value: number) => void,
) {
  requireNativeService();
  const stop = await listen<number>("yomiri://download-progress", (e) =>
    onProgress(e.payload),
  );
  try {
    return await invoke<string | null>("download_update", {
      version,
      extension,
      includePrerelease,
    });
  } finally {
    stop();
  }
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

export async function saveQuoteArchive(slides: string[]): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke("save_quote_archive", { slides });
}

export function bookmarkFeedback() {
  if (isTauriRuntime() && /Android/i.test(navigator.userAgent) && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
    void invoke<void>("bookmark_feedback").catch(() => undefined);
  }
}

export async function shareQuotePng(data: string): Promise<void> {
  if (isTauriRuntime()) await invoke("share_quote_png", { data });
}

export async function clearStaleTransfers(): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke("clear_stale_transfers");
}

export interface StorageReport {
  available?: number | null;
  sizes: Record<string, number>;
  total: number;
  missing: string[];
}
export async function storageReport(): Promise<StorageReport> {
  if (!isTauriRuntime()) return { sizes: {}, total: 0, missing: [] };
  return invoke<StorageReport>("storage_report");
}

export async function previewCover(url: string) {
  requireNativeService();
  return invoke<string>("preview_cover", { url });
}

export type ShelfFilters = Partial<{
  query: string;
  author: string;
  series: string;
  language: string;
  format: string;
  shelf: string;
  status: "" | "unread" | "reading" | "finished";
  available: boolean;
  stalled: boolean;
  any: boolean;
  favorite: boolean;
}>;
export interface DiscoveryHit {
  book: string;
  note: string | null;
  chapter: number;
  page: number | null;
  label: string;
}
export interface LibraryMatches {
  books: string[];
  total: number;
  authors: string[];
  series: string[];
  notes: DiscoveryHit[];
  words: DiscoveryHit[];
  pages: DiscoveryHit[];
}
export interface CatalogReference {
  key: string;
  title: string;
  author: string;
  source: string;
  language: string;
  published: string;
  formats: string[];
  wanted: boolean;
  pending: string | null;
  checked: string;
}
export interface LibraryOptions {
  rules: [string, ShelfFilters][];
  series: [string, string, number][];
  excluded: string[];
  distinct: [string, string][];
  saved: CatalogReference[];
  hidden: boolean;
}
export const initialLibraryOptions: LibraryOptions = {
  rules: [],
  series: [],
  excluded: [],
  distinct: [],
  saved: [],
  hidden: false,
};
export type LibraryChange =
  | { kind: "rule"; name: string; filters: ShelfFilters | null }
  | { kind: "series"; book: string; name: string; volume: number }
  | { kind: "distinct"; book: string; other: string }
  | { kind: "exclude"; book: string }
  | { kind: "reset" }
  | { kind: "hide"; hidden: boolean };
export interface ReadingPick {
  book: string;
  reason: "fits" | "resume" | "near" | "next" | "subject" | "new";
  minutes: [number, number] | null;
}
export type Intent = "resume" | "finish" | "new";
export async function libraryOptions(): Promise<LibraryOptions> {
  return isTauriRuntime() ? invoke("library_options") : initialLibraryOptions;
}
export async function changeLibrary(change: LibraryChange) {
  if (isTauriRuntime()) await invoke<void>("change_library", { change });
}
export async function discoverLibrary(
  filters: ShelfFilters,
  pages: boolean,
  limit: number,
): Promise<LibraryMatches> {
  if (isTauriRuntime())
    return invoke("discover_library", { input: { filters, pages, limit } });
  const books = (await listBooks(false)).filter(
    (b) =>
      !b.deleted_at &&
      [b.title, b.author]
        .join(" ")
        .toLowerCase()
        .includes(filters.query?.toLowerCase() ?? ""),
  );
  return {
    books: books.slice(0, limit).map((b) => b.id),
    total: books.length,
    authors: [],
    series: [],
    words: [],
    notes: [],
    pages: [],
  };
}
export async function chooseReading(
  intent: Intent,
  minutes: number,
  skip: string[],
): Promise<ReadingPick[]> {
  return isTauriRuntime()
    ? invoke("choose_reading", { intent, minutes, skip })
    : [];
}
export async function curatedCatalog(): Promise<OpdsFeed> {
  return isTauriRuntime()
    ? invoke("curated_catalog")
    : { title: "Penerbit BRIN", url: "", entries: [] };
}
export async function saveCatalogReference(
  key: string,
  token: string | null,
  wanted: boolean,
  pending: string | null,
) {
  if (isTauriRuntime())
    await invoke<void>("save_catalog_reference", {
      key,
      token,
      wanted,
      pending,
    });
}
export async function clearCatalogSession() {
  if (isTauriRuntime()) await invoke<void>("clear_catalog_session");
}
export async function cancelCatalogTransfer(token: string) {
  if (isTauriRuntime())
    await invoke<void>("cancel_catalog_transfer", { token });
}

export interface ListeningPosition {
  chapter: number;
  index: number;
  excerpt: string;
}
export interface ReaderState {
  searches: string[];
  history: string[];
  listening: ListeningPosition | null;
}
export type ReaderChange =
  | { kind: "search"; query: string }
  | { kind: "clear_searches" }
  | { kind: "lookup"; word: string }
  | { kind: "clear_history" | "finish" }
  | { kind: "listen"; position: ListeningPosition };
export type VocabExample = {
  chapter: number;
  anchor: TextAnchor | null;
  sentence: string;
};
const previewReader = new Map<string, ReaderState>();
// Keep deliberate seeks, completion and immediate reopen ordered per book.
const listeningWrites = new Map<string, Promise<void>>();
const failedListening = new Map<string, ReaderChange>();

export function hasPendingListeningWrites() {
  return listeningWrites.size > 0 || failedListening.size > 0;
}

export async function flushListeningWrites() {
  while (listeningWrites.size) await Promise.all(listeningWrites.values());
  // Retry only the most recent intent, through the same per-book queue.
  for (const [id, change] of failedListening) {
    void readerState(id, change).catch(() => {});
  }
  while (listeningWrites.size) await Promise.all(listeningWrites.values());
  if (failedListening.size) throw Error("listening_pending");
}

export async function readerState(
  bookId: string,
  change: ReaderChange | null = null,
): Promise<ReaderState> {
  if (isTauriRuntime()) {
    const send = () => invoke<ReaderState>("reader_state", { bookId, change });
    if (change && change.kind !== "listen" && change.kind !== "finish") return send();
    const previous = listeningWrites.get(bookId);
    const result = previous ? previous.then(send) : send();
    if (change) {
      failedListening.delete(bookId);
      const tail = result.then(
        () => {},
        () => {
          if (listeningWrites.get(bookId) === tail) failedListening.set(bookId, change);
        },
      ).finally(() => {
        if (listeningWrites.get(bookId) === tail) listeningWrites.delete(bookId);
      });
      listeningWrites.set(bookId, tail);
    }
    return result;
  }
  const state = previewReader.get(bookId) ?? { history: [], searches: [], listening: null };
  if (change?.kind === "search")
    state.searches = [change.query,...state.searches.filter(x=>x!==change.query)].slice(0,20);
  if (change?.kind === "clear_searches") state.searches=[];
  if (change?.kind === "lookup")
    state.history = [
      change.word,
      ...state.history.filter((x) => x !== change.word),
    ].slice(0, 20);
  if (change?.kind === "clear_history") state.history = [];
  if (change?.kind === "finish") state.listening = null;
  if (change?.kind === "listen") state.listening = change.position;
  previewReader.set(bookId, state);
  return state;
}
export async function vocabExamples(vocabId: string): Promise<VocabExample[]> {
  return isTauriRuntime() ? invoke("vocab_examples", { vocabId }) : [];
}
export async function saveVocabExample(
  bookId: string,
  word: string,
  definition: string | null,
  chapterTitle: string,
  example: VocabExample,
) {
  if (!isTauriRuntime())
    throw new Error(tr("Gagal menyimpan kata ke Kosakata."));
  return invoke<VocabWord>("save_vocab_example", {
    bookId,
    word,
    definition,
    chapterTitle,
    example,
  });
}
export async function translationPack(
  action: "read" | "install" | "remove" = "read",
): Promise<[string, string][]> {
  if (!isTauriRuntime()) return [];
  return invoke("translation_pack", { action });
}
export interface AudioClip {
  text: string;
  excerpt?: string;
  lang: string;
  pause: number;
}
type AudioRequest = {
  offset?: number;
  bookId?: string;
  chapter?: number;
  action: "start" | "stop" | "status" | "timer" | "voices" | "pause" | "play";
  token: string;
  index?: number;
  rate?: number;
  voice?: string;
  clips?: AudioClip[];
  deadline?: number;
  unplug?: boolean;
};
interface AudioStatus {
  state:
    | "playing"
    | "paused"
    | "stopped"
    | "loading"
    | "ended"
    | "sleep"
    | "error";
  index: number;
  voices?: { name: string; lang: string }[];
}
// The Android plugin is asynchronous. A late start must never overtake
// stop, or replace a newer queue after switching between narration and lookup.
let audioCommands = Promise.resolve();
export async function readerAudio(data: AudioRequest): Promise<AudioStatus> {
  if (!isTauriRuntime()) return { state: "stopped", index: 0 };
  const send=()=>invoke<AudioStatus>("reader_audio", {
    request: {
      index: 0,
      rate: 1,
      deadline: 0,
      unplug: true,
      voice: "",
      clips: [],
      ...data,
    },
  });
  if(data.action==="voices")return send();
  const pending=audioCommands.then(send);
  audioCommands=pending.then(()=>{},()=>{});
  return pending;
}

export async function studyBook(bookId:string,request:StudyRequest):Promise<Batch>{
  return isTauriRuntime()?invoke("study_book",{bookId,request}):previewStudy(request);
}
export async function studyReview(bookId:string,chapter:number,prefix:string):Promise<Review>{
  if (isTauriRuntime()) return invoke("study_review", {bookId,chapter,prefix});
  const normalized=prefix.trim().replace(/\s+/g," ");
  const text=normalized.slice(-220).replace(/^[\uDC00-\uDFFF]/,"").trim();
  const earlier=normalized.slice(0,normalized.length-text.length).toLowerCase();
  const previous=text ? {text,occurrence_in_section:earlier.split(text.toLowerCase()).length-1} : null;
  return {section:chapter,source:"text",recap:{terms:[],sentences:[],previous,words:0}};
}
export async function readerPackages():Promise<ReaderPackage[]>{
  return isTauriRuntime()?invoke("reader_packages"):[];
}
export async function readerIndex(bookId:string,remove=false):Promise<IndexUsage>{
  return isTauriRuntime()?invoke("reader_index",{bookId,remove}):{sections:0,bytes:0,ocr_bytes:0};
}
export async function studyModel(action:"status"|"install"|"remove"|"expand",digest="",query=""):Promise<ModelInfo>{
  return isTauriRuntime()?invoke("study_model",{action,digest,query}):{bytes:0,terms:[],cancelled:false};
}
