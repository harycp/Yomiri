import { coordinateSaves } from "../lib/librarySaves";
import { flushReadingActivity } from "../lib/readingTracker";
import { flushDrafts, hasPendingDrafts } from "../lib/noteDrafts";
import {createInkWriter} from "../lib/pdfInkWrites";
import { createPreferenceWriter } from "../lib/readerPreferenceWriter";
import { createProgressWriter } from "../lib/readingProgress";
import { tr } from "../lib/i18n";
import { create } from "zustand";
import {
  savePdfInkPage,clearPdfInkPage,
  type BookStyleOverride,
  saveBookStyleOverride,
  deleteBookStyleOverride,
  flushListeningWrites,
  hasPendingListeningWrites,
  type AppInfo,
  type AppTheme,
  type Book,
  type CustomFont,
  DEFAULT_USER_SETTINGS,
  type OpenedBookSession,
  type ReaderTypography,
  type ReadingProgress,
  type Shelf,
  type SyncConfigView,
  type SyncEventPayload,
  type SyncReport,
  type UserSettings,
  assignBookToShelf,
  closeBook,
  createShelf,
  deleteBook,
  deleteShelf,
  exportBookHdz,
  getAppInfo,
  getSettings,
  getSyncConfig,
  importBookPaths,
  listAllProgress,
  listBooks,
  listCustomFonts,
  listDeletedBooks,
  listShelfBooks,
  listShelves,
  markBookStatus,
  openBook,
  pickAndImportBooks,
  removeBookFromShelf,
  restoreBook,
  saveReadingProgress,
  saveSettings,
  syncNow,
  toggleBookFavorite,
  toggleBookPinned,
} from "../lib/tauri";

export type LibraryViewMode = "grid" | "card" | "list";
export type LibrarySort = "added" | "opened" | "title" | "author" | "progress";
export type LibraryStatusFilter = "all" | "unread" | "reading" | "finished";

const VIEW_KEY = "yomiri.library.viewMode";
const COVER_KEY = "yomiri.library.coverSize";

function readStoredViewMode(): LibraryViewMode {
  try {
    const v = localStorage.getItem(VIEW_KEY);
    if (v === "grid" || v === "card" || v === "list") return v;
  } catch {
    /* ignore */
  }
  return "grid";
}

function readStoredCoverSize(): number {
  try {
    const n = Number(localStorage.getItem(COVER_KEY));
    if (Number.isFinite(n) && n >= 110 && n <= 230) return n;
  } catch {
    /* ignore */
  }
  return 150;
}

export type NavSection =
  | "all"
  | "recent"
  | "favorites"
  | "notes"
  | "vocab"
  | "catalog"
  | "stats"
  | "sync"
  | "settings"
  | "trash";

export interface PendingJumpTarget {
  anchor?: string | null;
  example?:import("../lib/tauri").TextAnchor|null;
  chapterIndex: number;
  page?: number;
  noteId?: string;
  xpath?: string | null;
  nonce: number;
}

export interface OpenBookTab {
  focusMinutes?:number;
  focus?: import("../lib/focusSession").FocusRun;
  bookId: string;
  session: OpenedBookSession;
  currentSection: number;
  pendingJump?: PendingJumpTarget | null;
}

interface YomiriState {
  theme: AppTheme;
  settings: UserSettings;
  customFonts: CustomFont[];
  activeNav: NavSection;
  journeyBookId: string | null;
  showJourney: (bookId: string | null) => void;
  activeShelfId: string | null;
  sidebarOpen: boolean;
  viewMode: LibraryViewMode;
  coverSize: number;
  sortBy: LibrarySort;
  statusFilter: LibraryStatusFilter;
  commandPaletteOpen: boolean;
  searchQuery: string;
  appInfo: AppInfo | null;
  books: Book[];
  deletedBooks: Book[];
  shelfBooks: Book[];
  shelves: Shelf[];
  progressByBookId: Record<string, ReadingProgress>;
  openTabs: OpenBookTab[];
  activeTabId: string; // "library" or bookId
  loading: boolean;
  importing: boolean;
  statusMessage: string | null;

  // Personal sync & Modal state
  syncConfigView: SyncConfigView | null;
  syncing: boolean;
  lastSyncReport: SyncReport | null;
  metadataModalBook: Book | null;
  kindleModalBook: Book | null;

  setTheme: (theme: AppTheme) => void;
  cycleTheme: () => void;
  updateTypography: (patch: Partial<ReaderTypography>) => Promise<boolean>;
  updateSettings: (patch: Partial<UserSettings>) => void;
  addGlobalNoteTag: (tag: string) => void;
  refreshCustomFonts: () => Promise<void>;
  setActiveNav: (nav: NavSection) => void;
  selectShelf: (shelfId: string | null) => Promise<void>;
  toggleSidebar: () => void;
  setViewMode: (mode: LibraryViewMode) => void;
  setCoverSize: (size: number) => void;
  setSortBy: (sort: LibrarySort) => void;
  setStatusFilter: (f: LibraryStatusFilter) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setSearchQuery: (q: string) => Promise<void>;
  setActiveTab: (tabId: string) => void;
  setStatusMessage: (msg: string | null) => void;

  setSyncConfigView: (view: SyncConfigView | null) => void;
  refreshStorageState: () => Promise<void>;
  runSyncNow: () => Promise<SyncReport | null>;
  handleSyncEvent: (payload: SyncEventPayload) => Promise<void>;
  setMetadataModalBook: (book: Book | null) => void;
  setKindleModalBook: (book: Book | null) => void;
  applyUpdatedBook: (book: Book) => void;

  bootstrap: () => Promise<void>;
  refreshLibrary: () => Promise<void>;
  importViaDialog: () => Promise<void>;
  importPaths: (paths: string[]) => Promise<void>;
  openBookInTab: (bookId: string, background?: boolean) => Promise<void>;
  openBookAtLocation: (
    bookId: string,
    target: {
      anchor?: string | null;
      example?:import("../lib/tauri").TextAnchor|null;
      chapterIndex: number;
      page?: number;
      noteId?: string;
      xpath?: string | null;
    },
  ) => Promise<void>;
  clearPendingJump: (bookId: string) => void;
  closeBookTab: (bookId: string) => Promise<void>;
  setTabSection: (bookId: string, sectionIndex: number) => void;
  persistProgress: (progress: ReadingProgress) => Promise<void>;

  toggleFavorite: (book: Book) => Promise<void>;
  togglePinned: (book: Book) => Promise<void>;
  setBookReadStatus: (
    bookId: string,
    status: "unread" | "finished" | "reread",
  ) => Promise<void>;
  exportHdzPackage: (bookId: string) => Promise<void>;
  moveToTrash: (bookId: string) => Promise<void>;
  restoreFromTrash: (bookId: string) => Promise<void>;
  deletePermanently: (bookId: string) => Promise<void>;

  addShelf: (name: string) => Promise<void>;
  removeShelf: (shelfId: string) => Promise<void>;
  addBookToShelf: (shelfId: string, bookId: string) => Promise<void>;
  removeBookFromActiveShelf: (bookId: string) => Promise<void>;
}

const THEME_ORDER: AppTheme[] = ["obsidian_dark", "paper_light", "warm_sepia"];

function normalizeTheme(raw: string): AppTheme {
  if (raw === "paper_light" || raw === "warm_sepia") return raw;
  return "obsidian_dark";
}

function indexProgress(
  items: ReadingProgress[],
): Record<string, ReadingProgress> {
  const map: Record<string, ReadingProgress> = {};
  for (const item of items) {
    map[item.book_id] = item;
  }
  return map;
}

export const useYomiriStore = create<YomiriState>((set, get) => ({
  theme: "obsidian_dark",
  settings: DEFAULT_USER_SETTINGS,
  customFonts: [],
  activeNav: "all",
  journeyBookId: null,
  showJourney: (journeyBookId) => set({ activeNav: "stats", activeShelfId: null, activeTabId: "library", journeyBookId }),
  activeShelfId: null,
  sidebarOpen: true,
  viewMode: readStoredViewMode(),
  coverSize: readStoredCoverSize(),
  sortBy: "added",
  statusFilter: "all",
  commandPaletteOpen: false,
  searchQuery: "",
  appInfo: null,
  books: [],
  deletedBooks: [],
  shelfBooks: [],
  shelves: [],
  progressByBookId: {},
  openTabs: [],
  activeTabId: "library",
  loading: false,
  importing: false,
  statusMessage: null,

  syncConfigView: null,
  syncing: false,
  lastSyncReport: null,
  metadataModalBook: null,
  kindleModalBook: null,

  setStatusMessage: (statusMessage) => set({ statusMessage }),
  setSyncConfigView: (syncConfigView) => set({ syncConfigView }),
  setMetadataModalBook: (metadataModalBook) => set({ metadataModalBook }),
  setKindleModalBook: (kindleModalBook) => set({ kindleModalBook }),

  refreshStorageState: async () => {
    try {
      set({ syncConfigView: await getSyncConfig() });
    } catch {
      /* offline or unavailable */
    }
  },

  runSyncNow: async () => {
    if (get().syncing) return null;
    set({ syncing: true });
    try {
      const report = await syncNow();
      set({ lastSyncReport: report, statusMessage: report.status_message });
      await Promise.all([get().refreshStorageState(), get().refreshLibrary()]);
      return report;
    } catch (err) {
      set({ statusMessage: tr("Sinkronisasi gagal: {0}", String(err)) });
      await get().refreshStorageState();
      return null;
    } finally {
      set({ syncing: false });
    }
  },

  handleSyncEvent: async (payload) => {
    if (payload.report) {
      set({ lastSyncReport: payload.report });
    }
    await get().refreshStorageState();
    if (
      payload.report &&
      (payload.report.pulled_records > 0 || payload.report.downloaded_files > 0)
    ) {
      await get().refreshLibrary();
    }
  },

  applyUpdatedBook: (updated) => {
    set((s) => ({
      books: s.books.map((b) => (b.id === updated.id ? updated : b)),
      shelfBooks: s.shelfBooks.map((b) => (b.id === updated.id ? updated : b)),
      openTabs: s.openTabs.map((t) =>
        t.bookId === updated.id
          ? {
              ...t,
              session: {
                ...t.session,
                book: updated,
                metadata: {
                  ...t.session.metadata,
                  title: updated.title,
                  author: updated.author,
                  description: updated.description,
                  publisher: updated.publisher,
                  language: updated.language,
                  isbn: updated.isbn,
                },
              },
            }
          : t,
      ),
    }));
  },

  setTheme: (theme) => {
    document.documentElement.setAttribute("data-theme", theme);
    const nextSettings: UserSettings = {
      ...get().settings,
      theme,
      updated_at: new Date().toISOString(),
    };
    const previous = get().settings;
    set({ theme, settings: nextSettings });
    void persistPreferences(previous,nextSettings);
  },

  cycleTheme: () => {
    const idx = THEME_ORDER.indexOf(get().theme);
    const next = THEME_ORDER[(idx + 1) % THEME_ORDER.length];
    get().setTheme(next);
  },

  updateTypography: (patch) => {
    const cur = get().settings;
    const nextSettings: UserSettings = {
      ...cur,
      typography: { ...cur.typography, ...patch },
      updated_at: new Date().toISOString(),
    };
    set({ settings: nextSettings });
    return persistPreferences(cur,nextSettings);
  },

  updateSettings: (patch) => {
    const cur = get().settings;
    const nextSettings: UserSettings = {
      ...cur,
      ...patch,
      updated_at: new Date().toISOString(),
    };
    set({ settings: nextSettings });
    void persistPreferences(cur,nextSettings);
  },

  addGlobalNoteTag: (tag) => {
    const clean = tag.trim();
    if (!clean) return;
    const cur = get().settings;
    if (cur.note_tags.includes(clean)) return;
    const nextSettings: UserSettings = {
      ...cur,
      note_tags: [...cur.note_tags, clean],
      updated_at: new Date().toISOString(),
    };
    set({ settings: nextSettings });
    void persistPreferences(cur,nextSettings);
  },

  refreshCustomFonts: async () => {
    const customFonts = await listCustomFonts();
    set({ customFonts });
  },

  setActiveNav: (activeNav) => {
    set({ activeNav, searchQuery:"", activeShelfId: null, activeTabId: "library", journeyBookId: null });
    if (activeNav === "trash") {
      void listDeletedBooks().then((deletedBooks) => set({ deletedBooks }));
    }
  },

  selectShelf: async (shelfId) => {
    if (!shelfId) {
      set({ activeShelfId: null, shelfBooks: [] });
      return;
    }
    const shelfBooks = await listShelfBooks(shelfId);
    set({
      activeShelfId: shelfId,
      shelfBooks,
      activeNav: "all",
      activeTabId: "library",
    });
  },

  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setViewMode: (viewMode) => {
    try {
      localStorage.setItem(VIEW_KEY, viewMode);
    } catch {
      /* ignore */
    }
    set({ viewMode });
  },
  setCoverSize: (size) => {
    const coverSize = Math.max(110, Math.min(230, Math.round(size)));
    try {
      localStorage.setItem(COVER_KEY, String(coverSize));
    } catch {
      /* ignore */
    }
    set({ coverSize });
  },
  setSortBy: (sortBy) => set({ sortBy }),
  setStatusFilter: (statusFilter) => set({ statusFilter }),
  setCommandPaletteOpen: (commandPaletteOpen) => set({ commandPaletteOpen }),
  setActiveTab: (activeTabId) => set({ activeTabId }),

  setSearchQuery: async (q) => {
    set({ searchQuery: q.slice(0, 200) });
  },

  bootstrap: async () => {
    set({ loading: true });
    try {
      const [
        appInfo,
        books,
        deletedBooks,
        shelves,
        progressList,
        loadedSettings,
        customFonts,
        syncConfigView,
      ] = await Promise.all([
        getAppInfo(),
        listBooks(false),
        listDeletedBooks(),
        listShelves(),
        listAllProgress(),
        settingsWrites.flush("global").then(()=>getSettings()),
        listCustomFonts(),
        getSyncConfig().catch(() => null),
      ]);
      const theme = normalizeTheme(loadedSettings.theme);
      document.documentElement.setAttribute("data-theme", theme);
      set({
        appInfo,
        books,
        deletedBooks,
        shelves,
        progressByBookId: indexProgress(progressList),
        settings: { ...loadedSettings, theme },
        theme,
        customFonts,
        syncConfigView,
        loading: false,
      });
    } catch {
      set({ loading: false });
    }
  },

  refreshLibrary: async () => {
    const [books, deletedBooks, shelves, progressList] = await Promise.all([
      listBooks(false),
      listDeletedBooks(),
      listShelves(),
      listAllProgress(),
    ]);
    const activeShelfId = get().activeShelfId;
    const shelfBooks = activeShelfId ? await listShelfBooks(activeShelfId) : [];
    set({
      books,
      deletedBooks,
      shelves,
      shelfBooks,
      progressByBookId: indexProgress(progressList),
    });
  },

  importViaDialog: async () => {
    set({ importing: true, statusMessage: null });
    try {
      const imported = await pickAndImportBooks();
      if (imported.length > 0) {
        await get().refreshLibrary();
        set({
          statusMessage: tr(
            "{0} buku berhasil diimpor ke perpustakaan.",
            imported.length,
          ),
          activeTabId: "library",
        });
      }
    } catch (err) {
      set({ statusMessage: tr("Gagal mengimpor buku: {0}", String(err)) });
    } finally {
      set({ importing: false });
    }
  },

  importPaths: async (paths) => {
    if (paths.length === 0) return;
    set({ importing: true, statusMessage: null });
    try {
      const imported = await importBookPaths(paths);
      if (imported.length > 0) {
        await get().refreshLibrary();
        set({
          statusMessage: tr(
            "{0} buku berhasil diimpor ke perpustakaan.",
            imported.length,
          ),
        });
      }
    } catch (err) {
      set({ statusMessage: tr("Gagal mengimpor buku: {0}", String(err)) });
    } finally {
      set({ importing: false });
    }
  },

  openBookInTab: async (bookId, background = false) => {
    const existing = get().openTabs.find((t) => t.bookId === bookId);
    if (existing) {
      if (!background) set({ activeTabId: bookId });
      return;
    }
    try {
      await readingProgress.flush(bookId);
      const session = await openBook(bookId);
      const initialSection = Math.max(
        0,
        Math.min(
          session.progress?.chapter_index ?? 0,
          Math.max(session.sections.length - 1, 0),
        ),
      );
      const nextTab: OpenBookTab = {
        bookId,
        session,
        currentSection: initialSection,
        pendingJump: null,
      };
      set((s) => ({
        openTabs: s.openTabs.some((tab) => tab.bookId === bookId)
          ? s.openTabs
          : [...s.openTabs, nextTab],
        activeTabId: background ? s.activeTabId : bookId,
        progressByBookId: session.progress
          ? { ...s.progressByBookId, [bookId]: session.progress }
          : s.progressByBookId,
      }));
      if (!background) void get().refreshLibrary();
    } catch (err) {
      set({ statusMessage: tr("Gagal membuka buku: {0}", String(err)) });
    }
  },

  openBookAtLocation: async (bookId, target) => {
    await get().openBookInTab(bookId);
    if (!get().openTabs.some(t=>t.bookId===bookId)) return;
    const jump: PendingJumpTarget = {
      ...target,
      nonce: Date.now(),
    };
    set((s) => ({
      activeTabId: bookId,
      openTabs: s.openTabs.map((t) =>
        t.bookId === bookId
          ? {
              ...t,
              pendingJump: jump,
            }
          : t,
      ),
    }));
  },

  clearPendingJump: (bookId) => {
    set((s) => ({
      openTabs: s.openTabs.map((t) =>
        t.bookId === bookId ? { ...t, pendingJump: null } : t,
      ),
    }));
  },

  closeBookTab: async (bookId) => {
    await readingProgress.flush(bookId);
    await closeBook(bookId);
    set((s) => {
      const remaining = s.openTabs.filter((t) => t.bookId !== bookId);
      const nextActive =
        s.activeTabId === bookId
          ? (remaining[remaining.length - 1]?.bookId ?? "library")
          : s.activeTabId;
      return { openTabs: remaining, activeTabId: nextActive };
    });
  },

  setTabSection: (bookId, sectionIndex) => {
    set((s) => ({
      openTabs: s.openTabs.map((t) =>
        t.bookId === bookId ? { ...t, currentSection: sectionIndex } : t,
      ),
    }));
  },

  persistProgress: async (progress) => {
    // Keep the in-memory pointer available during a slow save or a rapid tab switch.
    const optimistic = { ...progress, cycle: get().progressByBookId[progress.book_id]?.cycle };
    const publish = (progress: ReadingProgress) => {
      set((s) => ({
        progressByBookId: { ...s.progressByBookId, [progress.book_id]: progress },
        openTabs: s.openTabs.map((tab) =>
          tab.bookId === progress.book_id
            ? { ...tab, session: { ...tab.session, progress } }
            : tab,
        ),
      }));
    };
    publish(optimistic);
    const cycle = await saveReadingProgress(progress);
    if (get().progressByBookId[progress.book_id] === optimistic && cycle) {
      publish({ ...progress, cycle });
    }
  },

  toggleFavorite: async (book) => {
    const updated = await toggleBookFavorite(book.id, !book.is_favorite);
    set((s) => ({
      books: s.books.map((b) => (b.id === updated.id ? updated : b)),
      shelfBooks: s.shelfBooks.map((b) => (b.id === updated.id ? updated : b)),
    }));
  },

  togglePinned: async (book) => {
    await toggleBookPinned(book.id, !book.is_pinned);
    await get().refreshLibrary();
  },

  setBookReadStatus: async (bookId, status) => {
    try {
      await readingProgress.flush(bookId);
      if (status !== "finished" && get().openTabs.some(t => t.bookId === bookId)) {
        await get().closeBookTab(bookId);
      }
      await markBookStatus(bookId, status);
      await get().refreshLibrary();
      if (status === "reread") {
        set({ statusMessage: null });
        await get().openBookInTab(bookId);
        return;
      }
      set({
        statusMessage: status === "finished"
          ? tr("Buku ditandai selesai.")
          : tr("Status buku direset ke belum dibaca."),
      });
    } catch {
      set({ statusMessage: tr("Status buku gagal disimpan.") });
    }
  },

  exportHdzPackage: async (bookId) => {
    try {
      const saved = await exportBookHdz(bookId);
      if (saved) {
        set({
          statusMessage: tr("Paket buku portabel .hdz berhasil diekspor."),
        });
      }
    } catch (err) {
      set({ statusMessage: tr("Gagal ekspor .hdz: {0}", String(err)) });
    }
  },

  moveToTrash: async (bookId) => {
    await get().closeBookTab(bookId);
    await deleteBook(bookId, false);
    await get().refreshLibrary();
    set({ statusMessage: tr("Buku dipindahkan ke Sampah.") });
  },

  restoreFromTrash: async (bookId) => {
    await restoreBook(bookId);
    await get().refreshLibrary();
    set({ statusMessage: tr("Buku berhasil dipulihkan dari Sampah.") });
  },

  deletePermanently: async (bookId) => {
    await get().closeBookTab(bookId);
    await deleteBook(bookId, true);
    await get().refreshLibrary();
    set({ statusMessage: tr("Buku dihapus permanen dari perpustakaan.") });
  },

  addShelf: async (name) => {
    const trimmed = name.trim();
    if (!trimmed) return;
    await createShelf(trimmed);
    const shelves = await listShelves();
    set({ shelves });
  },

  removeShelf: async (shelfId) => {
    await deleteShelf(shelfId);
    const shelves = await listShelves();
    set((s) => ({
      shelves,
      activeShelfId: s.activeShelfId === shelfId ? null : s.activeShelfId,
      shelfBooks: s.activeShelfId === shelfId ? [] : s.shelfBooks,
    }));
  },

  addBookToShelf: async (shelfId, bookId) => {
    await assignBookToShelf(shelfId, bookId);
    if (get().activeShelfId === shelfId) {
      const shelfBooks = await listShelfBooks(shelfId);
      set({ shelfBooks });
    }
    set({ statusMessage: tr("Buku ditambahkan ke rak.") });
  },

  removeBookFromActiveShelf: async (bookId) => {
    const shelfId = get().activeShelfId;
    if (!shelfId) return;
    await removeBookFromShelf(shelfId, bookId);
    const shelfBooks = await listShelfBooks(shelfId);
    set({ shelfBooks });
  },
}));

export const inkWrites=createInkWriter(
  page=>page.items.length?savePdfInkPage(page):clearPdfInkPage(page.book_id,page.page_index),
  ()=>useYomiriStore.getState().setStatusMessage(tr("Tinta belum tersimpan. Coba lagi sebelum menutup aplikasi.")),
);

export const readingProgress = createProgressWriter(
  (progress) => useYomiriStore.getState().persistProgress(progress),
  () =>
    useYomiriStore.getState().setStatusMessage(tr("Posisi baca gagal disimpan.")),
);

export const bookStyleWrites = createPreferenceWriter<BookStyleOverride | null>(
  (id, value) => value ? saveBookStyleOverride(value) : deleteBookStyleOverride(id),
);

const settingsWrites = createPreferenceWriter<UserSettings>((_,settings)=>saveSettings(settings));

function persistPreferences(previous:UserSettings,next:UserSettings) {
  return settingsWrites.write("global",previous,next,saved=>{
    if(useYomiriStore.getState().settings!==next)return;
    document.documentElement.setAttribute("data-theme",saved.theme);
    useYomiriStore.setState({settings:saved,theme:saved.theme,statusMessage:tr("Pilihan tampilan belum tersimpan.")});
  });
}

// Only the background subset runs when the window loses focus. Restore,
// update and close all wait for the complete set of writers.
export const { flushBackgroundChanges, saveLibraryChanges } = coordinateSaves([
  {
    save: readingProgress.beforeUpdate,
    pending: readingProgress.hasPending,
    background: readingProgress.flushAll,
  },
  {
    save: () => inkWrites.flushAll(true),
    pending: inkWrites.hasPending,
    background: () => inkWrites.flushAll(),
  },
  {
    save: () => flushDrafts(true),
    pending: hasPendingDrafts,
    background: () => flushDrafts(),
  },
  {
    save: () => flushReadingActivity(true),
    background: () => flushReadingActivity(),
  },
  { save: settingsWrites.flushAll, pending: settingsWrites.hasPending },
  { save: bookStyleWrites.flushAll, pending: bookStyleWrites.hasPending },
  { save: flushListeningWrites, pending: hasPendingListeningWrites },
]);
