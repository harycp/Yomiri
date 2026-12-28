import { UndoNote } from "../reader/UndoNote";
import { usePageSwipe } from "../../lib/usePageSwipe";
import { appLocale, tr } from "../../lib/i18n";
import { openWebSearch as launchSearch } from "../../lib/tauri";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  AlignLeft,
  ArrowLeft,
  Bookmark as BookmarkIcon,
  ChevronLeft,
  ChevronRight,
  FileText,
  Headphones,
  Highlighter,
  ListTree,
  MessageSquare,
  RotateCcw,
  ScanText,
  Search,
  Send,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import {
  type ExtractedFootnote,
  tryExtractFootnote,
} from "../../lib/footnoteEngine";
import {
  type ReadAloudSegment,
  clearReadAloudHighlight,
  extractPlainTextReadAloudSegments,
  extractProseReadAloudSegments,
  findInitialSegmentIndex,
  setReadAloudHighlight,
} from "../../lib/readAloudEngine";
import { paperSound } from "../../lib/paperAudio";
import { eventMatchesAction } from "../../lib/shortcuts";
import { useFocusSession } from "./FocusSession";
import { useIsMobile } from "../../lib/useIsMobile";
import {
  type FriendlyVoiceOption,
  OfflineSpeechController,
  type SleepTimerMode,
  discoverLocalVoices,
} from "../../lib/speechController";
import {
  analyzePdfDocumentProfile,
  selectPdfText,
  reflowPdfPage,
} from "../../lib/pdfReflowEngine";
import {
  type NoteBadgePin,
  type ResolvedHighlightEntry,
  applyChapterHighlights,
  captureTextAnchor,
  clearUserCssHighlights,
  computeNoteBadgePins,
  hitTestHighlights,
} from "../../lib/highlightEngine";
import {
  animateContainerScroll,
  applyAntiDriftSearchHighlight,
  buildLocationCfi,
  calculateByteWeightedProgress,
  clearAntiDriftSearchHighlight,
  findFirstVisibleBlock,
  resolveInternalLink,
  resolveXPath,
  resumePageIndex,
  resumeRange,
  splitHrefFragment,
} from "../../lib/readerEngine";
import {
  type RsvpToken,
  extractRsvpTokensFromProse,
  findPaperPreset,
  prepareConversion,
  runReadingAidsPipeline,
} from "../../lib/readingAids";
import {
  ActiveReadingTracker,
  formatDurationCompact,
  formatEtaMinutes,
} from "../../lib/readingTracker";
import {
  type BookSearchMatch,
  type BookStyleOverride,
  type Bookmark,
  type HighlightStyle,
  type Note,
  type PdfHighlightRange,
  type ReaderTypography,
  type SectionPayload,
  type TextAnchor,
  type TextRule,
  type TocNode,
  buildYomiriUrl,
  createBookmark,
  bookmarkFeedback,
  deleteBookStyleOverride,
  deleteBookmark,
  deleteNote,
  deleteTextRule,
  getBookSection,
  getBookStyleOverride,
  getOcrPage,
  listBookmarks,
  listResumePoints,
  type ReadingProgress,
  listNotes,
  listTextRules,
  ocrPdfPageBytes,
  pickAndImportFont,
  saveBookStyleOverride,
  searchInBook,
  upsertNote,
  upsertTextRule,
} from "../../lib/tauri";
import {
  type OpenBookTab,
  readingProgress,
  useYomiriStore,
} from "../../store/useYomiriStore";
import { type QuoteCardData, QuoteCardModal } from "../library/QuoteCardModal";
import { ComicViewer } from "./ComicViewer";
import { DictionaryPopover } from "./DictionaryPopover";
import { FixedDocumentViewer } from "./FixedDocumentViewer";
import { FootnotePopover } from "./FootnotePopover";
import { NoteEditorDrawer } from "./NoteEditorDrawer";
import { PaperTurnOverlay, type PaperTurnSnapshot } from "./PaperTurnOverlay";
import type { PdfSelectionPayload } from "./PdfCanvasViewer";
import { ReadAloudBar } from "./ReadAloudBar";
import { ReadingRulerOverlay } from "./ReadingRulerOverlay";
import { RsvpOverlay } from "./RsvpOverlay";
import {
  SelectionPopover,
  type SelectionPopoverAnchor,
} from "./SelectionPopover";
import { TocTree, collectSectionTocNodes, filterTocTree } from "./TocTree";
import { TypographyInspector } from "./TypographyInspector";

const PdfCanvasViewer = lazy(() =>
  import("./PdfCanvasViewer").then(m => ({ default: m.PdfCanvasViewer })),
);

interface ReaderWorkspaceProps {
  tab: OpenBookTab;
  suspended: boolean;
  webSearchUrl?: string;
}

type LeftPanelTab = "toc" | "search" | "bookmarks" | "notes";

interface PendingSearchTarget {
  query: string;
  occurrence: number;
}

interface ActiveSelectionState {
  mode: "reflowable" | "pdf";
  anchor: SelectionPopoverAnchor;
  textAnchor?: TextAnchor;
  pdfRange?: PdfHighlightRange;
  pageIndex?: number;
}

interface ReturnSnapshot {
  sectionIndex: number;
  page: number;
  scrollTop: number;
  xpath?: string | null;
  snippet?: string | null;
  label: string;
}

function measureContentColumnCount(
  scroller: HTMLElement,
  prose: HTMLElement,
  colStep: number,
  colGap: number,
): number {
  let contentSpan = 0;
  try {
    const range = document.createRange();
    range.selectNodeContents(prose);
    const rect = range.getBoundingClientRect();
    if (Number.isFinite(rect.width) && rect.width > 0) {
      contentSpan = rect.width;
    }
  } catch {
    contentSpan = 0;
  }

  if (contentSpan <= 0) {
    contentSpan = scroller.scrollWidth;
  }

  return Math.max(1, Math.round((contentSpan + colGap) / Math.max(colStep, 1)));
}

export function ReaderWorkspace({ tab, webSearchUrl, suspended }: ReaderWorkspaceProps) {
  const theme = useYomiriStore((s) => s.theme);
  const globalTypography = useYomiriStore((s) => s.settings.typography);
  const globalNoteTags = useYomiriStore((s) => s.settings.note_tags);
  const userShortcuts = useYomiriStore((s) => s.settings.shortcuts);
  const storeWebSearchUrl = useYomiriStore((s) => s.settings.web_search_url);
  const effectiveWebSearchUrl = webSearchUrl ?? storeWebSearchUrl;
  const customFonts = useYomiriStore((s) => s.customFonts);
  const protocolOrigin = useYomiriStore(
    (s) => s.appInfo?.protocol_origin ?? "http://yomiri.localhost",
  );
  const setTheme = useYomiriStore((s) => s.setTheme);
  const updateTypography = useYomiriStore((s) => s.updateTypography);
  const addGlobalNoteTag = useYomiriStore((s) => s.addGlobalNoteTag);
  const refreshCustomFonts = useYomiriStore((s) => s.refreshCustomFonts);
  const setActiveTab = useYomiriStore((s) => s.setActiveTab);
  const setActiveNav = useYomiriStore((s) => s.setActiveNav);
  const setTabSection = useYomiriStore((s) => s.setTabSection);
  const clearPendingJump = useYomiriStore((s) => s.clearPendingJump);
  const refreshLibrary = useYomiriStore((s) => s.refreshLibrary);
  const setStatusMessage = useYomiriStore((s) => s.setStatusMessage);
  const setKindleModalBook = useYomiriStore((s) => s.setKindleModalBook);

  const { session, currentSection, bookId, pendingJump } = tab;
  const isMobile = useIsMobile();
  const [tocOpen, setTocOpen] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth >= 768 : true,
  );
  const [mobileChromeVisible, setMobileChromeVisible] = useState(true);
  const [paperTurn, setPaperTurn] = useState<PaperTurnSnapshot | null>(null);
  const paginatedHostRef = useRef<HTMLDivElement | null>(null);
  const paperTurnIdRef = useRef(0);
  const dragProgressRef = useRef(0);
  const [leftTab, setLeftTab] = useState<LeftPanelTab>("toc");
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [tocFilter, setTocFilter] = useState("");
  const [sectionPayload, setSectionPayload] = useState<SectionPayload | null>(
    null,
  );
  const [loadingSection, setLoadingSection] = useState(false);
  const [sectionError, setSectionError] = useState<string | null>(null);
  const [pdfPageCount, setPdfPageCount] = useState<number | null>(null);
  const [pdfOutline, setPdfOutline] = useState<TocNode[] | null>(null);
  const [pdfViewMode, setPdfViewMode] = useState<"fixed" | "reflow">(
    () => session.book.format.toLowerCase() === "pdf" && session.progress?.cfi && !pendingJump ? "reflow" : "fixed",
  );
  const [rsvpPlaying, setRsvpPlaying] = useState(false);
  const [inkActive, setInkActive] = useState(false);
  const [pdfReflowMeta, setPdfReflowMeta] = useState({
    usedOcr: false,
    hasDigital: false,
    hasScan: false,
    scanning: false,
  });
  const [pdfSource, setPdfSource] = useState<{
    key: string;
    mode: "digital" | "image";
  } | null>(null);
  const attemptedScans = useRef(new Set<number>());

  // In-book search state
  const [searchInput, setSearchInput] = useState("");
  const [searchResults, setSearchResults] = useState<BookSearchMatch[]>([]);
  const [searching, setSearching] = useState(false);
  const [activeSearchQuery, setActiveSearchQuery] = useState("");

  // Phase 2: Annotations, Bookmarks, Per-Book Styles, Text Rules, Footnotes & Aids
  const [bookNotes, setBookNotes] = useState<Note[]>([]);
  const [bookBookmarks, setBookBookmarks] = useState<Bookmark[]>([]);
  const [bookStyleOverride, setBookStyleOverride] =
    useState<BookStyleOverride | null>(null);
  const [textRules, setTextRules] = useState<TextRule[]>([]);
  const [selectionState, setSelectionState] =
    useState<ActiveSelectionState | null>(null);
  const [deletedNote, setDeletedNote] = useState<Note | null>(null);
  const [editingNote, setEditingNote] = useState<Note | null>(null);
  const [footnote, setFootnote] = useState<ExtractedFootnote | null>(null);
  const [quoteCard, setQuoteCard] = useState<QuoteCardData | null>(null);
  const [dictLookup, setDictLookup] = useState<{
    word: string;
    sentence?: string;
    rect: { left: number; top: number; bottom: number; width: number };
  } | null>(null);

  // Phase 5: Offline Read Aloud (Zero-DOM CSS.highlights + Sleep Timer)
  const speechCtrlRef = useRef<OfflineSpeechController | null>(null);
  const readAloudSegmentsRef = useRef<ReadAloudSegment[]>([]);
  const readAloudPendingContinueRef = useRef(false);
  const readAloudEmptySkipsRef = useRef(0);
  const sleepDeadlineRef = useRef<number | null>(null);
  const sleepModeRef = useRef<SleepTimerMode>("off");
  const readAloudRateRef = useRef<number>(1);
  const readAloudVoiceRef = useRef<string | null>(null);
  const readAloudVoicesRef = useRef<FriendlyVoiceOption[]>([]);

  const [readAloudOpen, setReadAloudOpen] = useState(false);
  const [readAloudPlaying, setReadAloudPlaying] = useState(false);
  const [readAloudIndex, setReadAloudIndex] = useState(0);
  const [readAloudTotal, setReadAloudTotal] = useState(0);
  const [readAloudActiveText, setReadAloudActiveText] = useState("");
  const [readAloudRate, setReadAloudRate] = useState(1);
  const [readAloudVoices, setReadAloudVoices] = useState<FriendlyVoiceOption[]>(
    [],
  );
  const [readAloudVoiceUri, setReadAloudVoiceUri] = useState<string | null>(
    null,
  );
  const [sleepMode, setSleepMode] = useState<SleepTimerMode>("off");
  const [sleepRemainingSec, setSleepRemainingSec] = useState<number | null>(
    null,
  );
  const [noteBadges, setNoteBadges] = useState<NoteBadgePin[]>([]);
  const [returnBanner, setReturnBanner] = useState<ReturnSnapshot | null>(null);
  const [history, setHistory] = useState<ReadingProgress[]>([]);
  const [resumeNotice, setResumeNotice] = useState(() => pendingJump ? null : session.progress);
  const excerptRef = useRef<string | null>(null);
  const returnTop = useRef<number | null>(null);
  const peek = useRef<ReturnSnapshot | null>(null);
  useLayoutEffect(() => { peek.current = returnBanner; }, [returnBanner]);
  useEffect(() => {
    let active = true;
    void listResumePoints(bookId).then((rows) => {
      if (active && rows) setHistory(rows);
    }).catch(() => setStatusMessage(tr("Riwayat baca gagal dimuat.")));
    return () => { active = false; };
  }, [bookId, setStatusMessage]);
  const [rsvpState, setRsvpState] = useState<{
    tokens: RsvpToken[];
    blocks: HTMLElement[];
  } | null>(null);
  const [autoScrollActive, setAutoScrollActive] = useState(false);
  const [sessionSeconds, setSessionSeconds] = useState(0);
  const [etaMinutes, setEtaMinutes] = useState<number | null>(null);
  const [overlapPicker, setOverlapPicker] = useState<{
    x: number;
    y: number;
    notes: Note[];
  } | null>(null);
  const [bookmarkFilter, setBookmarkFilter] = useState("");
  const [bookmarkSort, setBookmarkSort] = useState<
    "date_desc" | "date_asc" | "progress_asc" | "progress_desc"
  >("date_desc");
  const [noteFilter, setNoteFilter] = useState("");
  const [noteSort, setNoteSort] = useState<
    "date_desc" | "date_asc" | "progress_asc" | "progress_desc"
  >("progress_asc");
  const [zenParagraphs, setZenParagraphs] = useState<string[]>([]);
  const [zenParagraphIndex, setZenParagraphIndex] = useState(0);

  // Pagination geometry state (reflowable single / double modes)
  const [stageSize, setStageSize] = useState<{ width: number; height: number }>(
    { width: 880, height: 640 },
  );
  const [currentPage, setCurrentPage] = useState(0);
  const [totalPages, setTotalPages] = useState(1);
  const [needsTailSpacer, setNeedsTailSpacer] = useState(false);
  const [scrollRatio, setScrollRatio] = useState(0);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const proseRef = useRef<HTMLElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const resolvedHighlightsRef = useRef<ResolvedHighlightEntry[]>([]);
  const trackerRef = useRef<ActiveReadingTracker | null>(null);
  const savingSelectionRef = useRef(false);
  const zenBlocksRef = useRef<HTMLElement[]>([]);

  const [positionedSection, setPositionedSection] =
    useState<SectionPayload | null>(null);
  const resumePageRef = useRef<number | null>(null);
  const cancelAnimRef = useRef<(() => void) | null>(null);
  const lastWheelTurnRef = useRef<number>(0);

  // Pending post-load navigation goals
  const pendingPageGoalRef = useRef<"start" | "end" | null>("start");
  const pendingAnchorRef = useRef<string | null>(null);
  const pendingSearchRef = useRef<PendingSearchTarget | null>(null);
  const pendingRestoreXPathRef = useRef<string | null>(null);
  const pendingHighlightNoteIdRef = useRef<string | null>(null);
  const restoredBookRef = useRef<string | null>(null);

  const format = session.book.format.toLowerCase();
  const isPdf = format === "pdf";
  const isPdfReflow = isPdf && pdfViewMode === "reflow";
  const isComic =
    format === "cbz" ||
    format === "cbr" ||
    format === "cbt" ||
    format === "cb7" ||
    ((format === "umd" || format === "azw3" || format === "mobi") &&
      session.layout === "fixed");
  const isFixedDoc =
    format === "xps" ||
    format === "oxps" ||
    format === "ofd" ||
    format === "pptx" ||
    format === "ppt" ||
    format === "djvu";
  const isReflowable = (!isPdf && !isComic && !isFixedDoc) || isPdfReflow;

  useEffect(() => {
    setPdfSource(null);
    attemptedScans.current.clear();
  }, [bookId]);

  // Merge effective typography: global + per-book sparse override when enabled
  const typography: ReaderTypography = useMemo(() => {
    if (bookStyleOverride?.enabled && bookStyleOverride.style_patch) {
      return {
        ...globalTypography,
        ...bookStyleOverride.style_patch,
        text_color: {
          ...globalTypography.text_color,
          ...(bookStyleOverride.style_patch.text_color ?? {}),
        },
      };
    }
    return globalTypography;
  }, [globalTypography, bookStyleOverride]);

  const isVerticalMode = typography.direction === "verticalrl";
  const isPaginated =
    isReflowable && typography.view_mode !== "scroll" && !isVerticalMode;
  const isDouble =
    !isMobile &&
    isPaginated &&
    typography.view_mode === "double" &&
    stageSize.width >= 700;
  const isRtl = typography.direction === "rtl";

  const totalUnits = Math.max(
    isPdf && pdfPageCount ? pdfPageCount : session.sections.length,
    1,
  );

  // Resolve reader canvas background & foreground colors (Custom Hex > Preset > Workspace Theme)
  const effectivePaperColors = useMemo(() => {
    if (typography.custom_bg_hex || typography.custom_fg_hex) {
      return {
        bg: typography.custom_bg_hex || "var(--hr-bg)",
        fg: typography.custom_fg_hex || "var(--hr-text)",
      };
    }
    const preset = findPaperPreset(typography.preset_theme);
    if (preset) {
      return { bg: preset.bg, fg: preset.fg };
    }
    return { bg: "var(--hr-bg)", fg: "var(--hr-text)" };
  }, [
    typography.custom_bg_hex,
    typography.custom_fg_hex,
    typography.preset_theme,
  ]);

  const pageTurnMode = typography.page_turn_mode ?? "curl";
  const pageTurnSoundEnabled = typography.page_turn_sound ?? true;
  const pageTurnSoundVolume = typography.page_turn_sound_volume ?? 0.55;

  const isDarkPaper = useMemo(() => {
    const raw = effectivePaperColors.bg;
    const hexMatch = /^#([0-9a-f]{6})$/i.exec(raw.trim());
    if (hexMatch) {
      const n = parseInt(hexMatch[1], 16);
      const r = (n >> 16) & 255;
      const g = (n >> 8) & 255;
      const b = n & 255;
      return 0.299 * r + 0.587 * g + 0.114 * b < 130;
    }
    return theme === "obsidian_dark";
  }, [effectivePaperColors.bg, theme]);

  const paperBgRef = useRef<string>(effectivePaperColors.bg);
  const pageMetricsRef = useRef({
    colWidth: 640,
    colGap: 48,
    viewportWidth: 640,
    viewportHeight: 640,
  });
  const proseStyleRef = useRef<React.CSSProperties>({});
  useEffect(() => {
    if (effectivePaperColors.bg.startsWith("#")) {
      paperBgRef.current = effectivePaperColors.bg;
      return;
    }
    if (stageRef.current) {
      const computed = window.getComputedStyle(
        stageRef.current,
      ).backgroundColor;
      if (computed && computed !== "rgba(0, 0, 0, 0)") {
        paperBgRef.current = computed;
        return;
      }
    }
    paperBgRef.current =
      theme === "obsidian_dark"
        ? "#18181a"
        : theme === "warm_sepia"
          ? "#f3ede2"
          : "#f6f6f4";
  }, [effectivePaperColors.bg, theme]);

  const launchPaperCurl = useCallback(
    (opts: {
      direction: "next" | "prev";
      fromPage: number;
      targetPage: number;
      fromScrollLeft: number;
      toScrollLeft: number;
      initialProgress?: number;
      dragging?: boolean;
      cancelBack?: boolean;
      playAudio?: boolean;
      audioIntensity?: number;
    }) => {
      const scroller = scrollerRef.current;
      const prose = proseRef.current;
      if (!scroller || !prose || !isPaginated) return false;

      const effectiveForward = isRtl
        ? opts.direction === "prev"
        : opts.direction === "next";
      const id = ++paperTurnIdRef.current;
      const resolvedBg = effectivePaperColors.bg.startsWith("#")
        ? effectivePaperColors.bg
        : theme === "obsidian_dark"
          ? "#18181a"
          : theme === "warm_sepia"
            ? "#f3ede2"
            : "#f6f6f4";

      if (opts.playAudio && pageTurnSoundEnabled) {
        paperSound.playTurn({
          direction: opts.cancelBack
            ? "settle"
            : opts.direction === "next"
              ? "forward"
              : "backward",
          volume: pageTurnSoundVolume,
          intensity: opts.audioIntensity ?? 1,
        });
      }

      // Immediately advance live scroller underneath ONLY when the overlay covers departing pixels
      const advanceImmediately =
        opts.cancelBack !== true && (isDouble || effectiveForward);
      if (advanceImmediately) {
        scroller.scrollLeft = opts.toScrollLeft;
        scroller.scrollTop = 0;
        if (!opts.dragging) setCurrentPage(opts.targetPage);
      } else if (opts.cancelBack) {
        scroller.scrollLeft = opts.fromScrollLeft;
        scroller.scrollTop = 0;
      }

      const pm = pageMetricsRef.current;
      const host = paginatedHostRef.current;
      const hostRect = host?.getBoundingClientRect();
      const scrollerRect = scroller.getBoundingClientRect();
      const stageWidth = Math.max(
        pm.viewportWidth,
        Math.round(hostRect?.width ?? pm.viewportWidth),
      );
      const stageHeight = Math.max(
        pm.viewportHeight,
        Math.round(hostRect?.height ?? pm.viewportHeight),
      );
      const contentOffsetX = hostRect ? scrollerRect.left - hostRect.left : 0;
      const contentOffsetY = hostRect ? scrollerRect.top - hostRect.top : 0;

      setPaperTurn({
        id,
        direction: opts.direction,
        isDouble,
        isRtl,
        stageWidth,
        stageHeight,
        contentOffsetX,
        contentOffsetY,
        viewportWidth: pm.viewportWidth,
        viewportHeight: pm.viewportHeight,
        colWidth: pm.colWidth,
        colGap: pm.colGap,
        fromScrollLeft: opts.fromScrollLeft,
        toScrollLeft: opts.toScrollLeft,
        paperBg: resolvedBg,
        paperFg: effectivePaperColors.fg,
        isDark: isDarkPaper,
        clonedProseHtml: prose.innerHTML,
        proseStyle: proseStyleRef.current,
        proseClassName: `hr-book-scope hr-reader-prose ${typography.paragraph_focus ? "hr-focus-mode" : ""}`,
        initialProgress: opts.initialProgress ?? 0,
        dragging: opts.dragging ?? false,
        cancelBack: opts.cancelBack ?? false,
        onComplete: (completed) => {
          if (paperTurnIdRef.current !== id) return;
          if (completed) {
            scroller.scrollLeft = opts.toScrollLeft;
            scroller.scrollTop = 0;
            setCurrentPage(opts.targetPage);
          } else {
            scroller.scrollLeft = opts.fromScrollLeft;
            scroller.scrollTop = 0;
            setCurrentPage(opts.fromPage);
          }
          setPaperTurn(null);
        },
      });
      return true;
    },
    [
      effectivePaperColors.bg,
      effectivePaperColors.fg,
      isDarkPaper,
      isDouble,
      isPaginated,
      isRtl,
      pageTurnSoundEnabled,
      pageTurnSoundVolume,
      theme,
      typography.paragraph_focus,
    ],
  );

  // Patch typography (writes to Per-Book Override when enabled, else Global Settings)
  const handlePatchTypography = useCallback(
    (patch: Partial<ReaderTypography>) => {
      if (bookStyleOverride?.enabled) {
        const nextOverride: BookStyleOverride = {
          ...bookStyleOverride,
          style_patch: {
            ...(bookStyleOverride.style_patch ?? {}),
            ...patch,
          },
          updated_at: new Date().toISOString(),
        };
        setBookStyleOverride(nextOverride);
        void saveBookStyleOverride(nextOverride);
      } else {
        updateTypography(patch);
      }
    },
    [bookStyleOverride, updateTypography],
  );

  const handleTogglePerBookOverride = useCallback(
    (enabled: boolean) => {
      const next: BookStyleOverride = {
        book_id: bookId,
        enabled,
        style_patch: bookStyleOverride?.style_patch ?? {},
        custom_css: bookStyleOverride?.custom_css ?? "",
        updated_at: new Date().toISOString(),
      };
      setBookStyleOverride(next);
      void saveBookStyleOverride(next);
    },
    [bookId, bookStyleOverride],
  );

  const handleUpdateBookCustomCss = useCallback(
    (css: string) => {
      const next: BookStyleOverride = {
        book_id: bookId,
        enabled: bookStyleOverride?.enabled ?? false,
        style_patch: bookStyleOverride?.style_patch ?? {},
        custom_css: css,
        updated_at: new Date().toISOString(),
      };
      setBookStyleOverride(next);
      void saveBookStyleOverride(next);
    },
    [bookId, bookStyleOverride],
  );

  const handleResetBookOverride = useCallback(() => {
    setBookStyleOverride(null);
    void deleteBookStyleOverride(bookId);
    setStatusMessage(tr("Gaya khusus buku direset ke pengaturan global."));
  }, [bookId, setStatusMessage]);

  const reloadBookData = useCallback(async () => {
    const [notes, bookmarks, overrideCfg, rules] = await Promise.all([
      listNotes({ book_id: bookId, sort_by: "progress_asc" }),
      listBookmarks(bookId),
      getBookStyleOverride(bookId),
      listTextRules(bookId),
    ]);
    setBookNotes(notes);
    setBookBookmarks(bookmarks);
    setBookStyleOverride(overrideCfg);
    setTextRules(rules);
  }, [bookId]);

  useEffect(() => {
    void reloadBookData();
  }, [reloadBookData]);

  // Track only the foreground reader and flush before leaving this book.
  useEffect(() => {
    const tracker = new ActiveReadingTracker(bookId, {
      pace: session.reading_pace,
      onSessionTick: (secs) => setSessionSeconds(secs),
    });
    trackerRef.current = tracker;
    tracker.start();
    return () => {
      tracker.stop();
      trackerRef.current = null;
    };
  }, [bookId]);

  // Compute pixel-exact multi-column pagination geometry with responsive margins
  // and optimal editorial book measure (~66-74 chars/line at default settings).
  const pageMetrics = useMemo(() => {
    const compact = isMobile || stageSize.width < 640;
    const padY = compact
      ? Math.min(Math.max(16, typography.margin_vertical_px), 28)
      : Math.min(
          Math.max(16, typography.margin_vertical_px),
          Math.floor(stageSize.height * 0.18),
        );
    const availH = Math.max(1, stageSize.height - padY * 2);

    if (isDouble) {
      const doubleCanvas = Math.min(stageSize.width, 1360);
      const padX = Math.min(
        Math.max(16, typography.margin_horizontal_px),
        Math.floor(doubleCanvas * 0.16),
      );
      const availW = Math.max(380, doubleCanvas - padX * 2);
      const colGap = Math.max(24, Math.min(96, typography.page_gap_px || 56));
      const colWidth = Math.max(160, Math.floor((availW - colGap) / 2));
      const viewportWidth = colWidth * 2 + colGap;
      const colStep = colWidth + colGap;
      const spreadStride = colStep * 2;
      return {
        padY,
        colGap,
        colWidth,
        viewportWidth,
        viewportHeight: availH,
        colStep,
        stride: spreadStride,
      };
    }

    const singleCanvas = Math.min(stageSize.width, 860);
    const padX = compact
      ? Math.min(Math.max(18, typography.margin_horizontal_px), 28)
      : Math.min(
          Math.max(16, typography.margin_horizontal_px),
          Math.floor(singleCanvas * 0.28),
        );
    const colGap = 48;
    const colWidth = Math.max(1, singleCanvas - padX * 2);
    const colStep = colWidth + colGap;
    return {
      padY,
      colGap,
      colWidth,
      viewportWidth: colWidth,
      viewportHeight: availH,
      colStep,
      stride: colStep,
    };
  }, [
    isDouble,
    isMobile,
    stageSize.width,
    stageSize.height,
    typography.margin_horizontal_px,
    typography.margin_vertical_px,
    typography.page_gap_px,
  ]);
  pageMetricsRef.current = {
    colWidth: pageMetrics.colWidth,
    colGap: pageMetrics.colGap,
    viewportWidth: pageMetrics.viewportWidth,
    viewportHeight: pageMetrics.viewportHeight,
  };

  // Seed initial XPath restore once per opened book tab
  useEffect(() => {
    if (restoredBookRef.current === bookId) return;
    restoredBookRef.current = bookId;
    setPdfOutline(null);
    setPdfPageCount(null);
    setSearchInput("");
    setSearchResults([]);
    setActiveSearchQuery("");
    setSelectionState(null);
    setOverlapPicker(null);
    setBookmarkFilter("");
    setNoteFilter("");
    setZenParagraphs([]);
    setZenParagraphIndex(0);
    setFootnote(null);
    setEditingNote(null);
    setReturnBanner(null);
    setAutoScrollActive(false);
    setRsvpState(null);
    clearAntiDriftSearchHighlight();
    clearUserCssHighlights();

    const saved = session.progress;
    if (
      saved &&
      !pendingJump &&
      saved.chapter_index === currentSection &&
      (!isPdf || isPdfReflow)
    ) {
      pendingRestoreXPathRef.current = saved.xpath ?? null;
      resumePageRef.current = saved.page;
      excerptRef.current = saved.snippet_text ?? null;
    } else {
      pendingRestoreXPathRef.current = null;
    }
  }, [bookId, currentSection, isPdf, isPdfReflow, pendingJump, session.progress]);

  // Clean up CSS highlights and animation frame on unmount
  useEffect(() => {
    return () => {
      clearAntiDriftSearchHighlight();
      clearUserCssHighlights();
      cancelAnimRef.current?.();
    };
  }, []);

  // Measure reflowable stage dimensions via ResizeObserver
  useEffect(() => {
    const el = stageRef.current;
    if (!el || !isReflowable) return;
    const update = () => {
      const { clientWidth: width, clientHeight: height } = el;
      if (width && height) setStageSize({ width, height });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [isReflowable, tocOpen, inspectorOpen, editingNote]);

  const scrollToPageIndex = useCallback(
    (pageIdx: number, animated: boolean) => {
      const scroller = scrollerRef.current;
      if (!scroller || !isPaginated) return;
      const clamped = Math.max(
        0,
        Math.min(pageIdx, Math.max(totalPages - 1, 0)),
      );
      const fromPage = currentPage;
      const fromScrollLeft = scroller.scrollLeft;
      const targetLeft = isRtl
        ? -(clamped * pageMetrics.stride)
        : clamped * pageMetrics.stride;

      cancelAnimRef.current?.();
      if (
        animated &&
        clamped !== fromPage &&
        Math.abs(clamped - fromPage) === 1 &&
        pageTurnMode === "curl"
      ) {
        const direction: "next" | "prev" = clamped > fromPage ? "next" : "prev";
        if (
          launchPaperCurl({
            direction,
            fromPage,
            targetPage: clamped,
            fromScrollLeft,
            toScrollLeft: targetLeft,
            playAudio: true,
          })
        ) {
          return;
        }
      }

      if (paperTurn) {
        paperTurnIdRef.current += 1;
        setPaperTurn(null);
      }

      if (animated && pageTurnMode !== "none") {
        if (clamped !== fromPage && pageTurnSoundEnabled) {
          paperSound.playTurn({
            direction: clamped > fromPage ? "forward" : "backward",
            volume: pageTurnSoundVolume,
            intensity: 0.75,
          });
        }
        cancelAnimRef.current = animateContainerScroll(
          scroller,
          targetLeft,
          0,
          170,
        );
      } else {
        scroller.scrollLeft = targetLeft;
        scroller.scrollTop = 0;
        if (clamped !== fromPage && pageTurnSoundEnabled && animated) {
          paperSound.playTurn({
            direction: clamped > fromPage ? "forward" : "backward",
            volume: pageTurnSoundVolume,
            intensity: 0.55,
          });
        }
      }
      setCurrentPage(clamped);
    },
    [
      currentPage,
      isPaginated,
      isRtl,
      launchPaperCurl,
      pageMetrics.stride,
      pageTurnMode,
      pageTurnSoundEnabled,
      pageTurnSoundVolume,
      paperTurn,
      totalPages,
    ],
  );

  // Jump viewport directly to a DOM element or Range (works in scroll, single, and double)
  const revealDomTarget = useCallback(
    (target: Element | Range, animated = false) => {
      const scroller = scrollerRef.current;
      if (!scroller) return;
      const rect = target.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) return;
      const scrollerRect = scroller.getBoundingClientRect();

      if (isPaginated) {
        const offsetFromStart = isRtl
          ? scrollerRect.right - rect.right + Math.abs(scroller.scrollLeft)
          : rect.left - scrollerRect.left + scroller.scrollLeft;
        const pageIdx = Math.max(
          0,
          Math.floor(Math.max(0, offsetFromStart + 2) / pageMetrics.stride),
        );
        scrollToPageIndex(pageIdx, animated);
      } else {
        const nextTop = Math.max(
          0,
          scroller.scrollTop + (rect.top - scrollerRect.top) - 28,
        );
        cancelAnimRef.current?.();
        if (animated) {
          cancelAnimRef.current = animateContainerScroll(
            scroller,
            scroller.scrollLeft,
            nextTop,
            170,
          );
        } else {
          scroller.scrollTop = nextTop;
        }
      }
    },
    [isPaginated, isRtl, pageMetrics.stride, scrollToPageIndex],
  );

  const findAnchorElement = useCallback((fragment: string): Element | null => {
    const root = proseRef.current;
    if (!root || !fragment) return null;
    const byId = root.querySelector(`[id="${CSS.escape(fragment)}"]`);
    if (byId) return byId;
    return root.querySelector(`a[name="${CSS.escape(fragment)}"]`);
  }, []);

  const captureReturnPoint = useCallback(
    (label: string) => {
      if (peek.current) return;
      void readingProgress.flush(bookId);
      const scroller = scrollerRef.current;
      const prose = proseRef.current;
      const visible = scroller && prose ? findFirstVisibleBlock(scroller, prose, typography.view_mode) : null;
      setReturnBanner((previous) => previous ?? ({
        xpath: visible?.xpath,
        snippet: visible?.snippet,
        sectionIndex: currentSection,
        page: currentPage,
        scrollTop: scrollerRef.current?.scrollTop ?? 0,
        label,
      }));
    },
    [bookId, currentPage, currentSection, typography.view_mode],
  );

  const goToSection = useCallback(
    (
      nextIndex: number,
      opts?: {
        pageGoal?: "start" | "end";
        anchor?: string | null;
        recordReturn?: boolean;
      },
    ) => {
      if (opts?.recordReturn) {
        const curTitle =
          session.sections[currentSection]?.title ??
          tr("Bagian {0}", currentSection + 1);
        captureReturnPoint(curTitle);
      }
      const clamped = Math.max(0, Math.min(nextIndex, totalUnits - 1));
      pendingPageGoalRef.current = opts?.pageGoal ?? "start";
      pendingAnchorRef.current = opts?.anchor ?? null;
      setSelectionState(null);
      setFootnote(null);

      if (clamped === currentSection) {
        if (opts?.anchor) {
          const anchorEl = findAnchorElement(opts.anchor);
          if (anchorEl) revealDomTarget(anchorEl, true);
        } else if (isPaginated) {
          scrollToPageIndex(
            opts?.pageGoal === "end" ? Math.max(totalPages - 1, 0) : 0,
            true,
          );
        } else if (scrollerRef.current) {
          scrollerRef.current.scrollTop = 0;
        }
        return;
      }

      setTabSection(bookId, clamped);
    },
    [
      bookId,
      captureReturnPoint,
      currentSection,
      findAnchorElement,
      isPaginated,
      revealDomTarget,
      scrollToPageIndex,
      session.sections,
      setTabSection,
      totalPages,
      totalUnits,
    ],
  );

  // Consume external jump targets (e.g. from global NotesWorkspace)
  useEffect(() => {
    if (!pendingJump) return;
    void readingProgress.flush(bookId);
    const original = useYomiriStore.getState().progressByBookId[bookId] ?? session.progress;
    if (original) {
      setReturnBanner(previous => previous ?? {
        sectionIndex: original.chapter_index,
        label: original.chapter_title ?? "",
        page: Math.max(0, original.page - 1),
        xpath: original.xpath, snippet: original.snippet_text, scrollTop: 0,
      });
    }
    resumePageRef.current = null;
    if (pendingJump.xpath) {
      pendingRestoreXPathRef.current = pendingJump.xpath;
    }
    if (pendingJump.noteId) {
      pendingHighlightNoteIdRef.current = pendingJump.noteId;
    }
    if (pendingJump.chapterIndex !== currentSection) {
      setTabSection(bookId, pendingJump.chapterIndex);
    } else if (pendingJump.noteId) {
      const hit = resolvedHighlightsRef.current.find(
        (e) => e.note.id === pendingJump.noteId,
      );
      if (hit) {
        revealDomTarget(hit.range, true);
        pendingHighlightNoteIdRef.current = null;
      }
    } else if (pendingJump.xpath && proseRef.current) {
      const el = resolveXPath(pendingJump.xpath, proseRef.current);
      if (el) revealDomTarget(el, true);
      pendingRestoreXPathRef.current = null;
    }
    clearPendingJump(bookId);
  }, [
    bookId,
    clearPendingJump,
    currentSection,
    pendingJump,
    revealDomTarget,
    setTabSection,
  ]);

  const nextStep = useCallback(() => {
    if (isPaginated) {
      if (currentPage < totalPages - 1) {
        scrollToPageIndex(currentPage + 1, true);
        return;
      }
      if (currentSection < totalUnits - 1) {
        if (pageTurnSoundEnabled) {
          paperSound.playTurn({
            direction: "forward",
            volume: pageTurnSoundVolume,
            intensity: 0.9,
          });
        }
        goToSection(currentSection + 1, { pageGoal: "start" });
      }
      return;
    }
    if (currentSection < totalUnits - 1) {
      goToSection(currentSection + 1, { pageGoal: "start" });
    }
  }, [
    currentPage,
    currentSection,
    goToSection,
    isPaginated,
    pageTurnSoundEnabled,
    pageTurnSoundVolume,
    scrollToPageIndex,
    totalPages,
    totalUnits,
  ]);

  const prevStep = useCallback(() => {
    if (isPaginated) {
      if (currentPage > 0) {
        scrollToPageIndex(currentPage - 1, true);
        return;
      }
      if (currentSection > 0) {
        if (pageTurnSoundEnabled) {
          paperSound.playTurn({
            direction: "backward",
            volume: pageTurnSoundVolume,
            intensity: 0.9,
          });
        }
        goToSection(currentSection - 1, { pageGoal: "end" });
      }
      return;
    }
    if (currentSection > 0) {
      goToSection(currentSection - 1, { pageGoal: "start" });
    }
  }, [
    currentPage,
    currentSection,
    goToSection,
    isPaginated,
    pageTurnSoundEnabled,
    pageTurnSoundVolume,
    scrollToPageIndex,
    totalUnits,
  ]);

  const sourceKey = bookId + ":" + currentSection;
  const sourceMode = pdfSource?.key === sourceKey ? pdfSource.mode : "auto";

  // Load reflowable section HTML + scoped CSS (or spatial PDF Reflow HTML when PDF is in Reflow mode)
  useEffect(() => {
    if (!isReflowable) return;
    let cancelled = false;
    let releasePdf: (() => void) | null = null;
    setPositionedSection(null);
    setLoadingSection(true);
    setSectionError(null);
    setNeedsTailSpacer(false);

    if (isPdfReflow) {
      setPdfReflowMeta({
        usedOcr: false,
        hasDigital: false,
        hasScan: false,
        scanning: false,
      });
      void (async () => {
        try {
          const { acquirePdfDocument, hasPageSizedImage, renderPdfPageToPngBytes } =
            await import("../../lib/pdfDocumentCache");
          if (cancelled) return;
          const acquired = await acquirePdfDocument(bookId, protocolOrigin);
          if (cancelled) {
            acquired.release();
            return;
          }
          releasePdf = acquired.release;
          setPdfPageCount(acquired.doc.numPages);

          const [profile, cached] = await Promise.all([
            analyzePdfDocumentProfile(acquired.doc),
            getOcrPage(bookId, currentSection).catch(() => null),
          ]);
          if (cancelled) return;
          let scan = cached?.plainText.trim() ? cached : null;
          const digital = await reflowPdfPage(
            acquired.doc,
            currentSection,
            profile,
          );
          if (cancelled) return;
          const hasDigital = Boolean(digital.charCount);
          const shouldCheck =
            !scan &&
            sourceMode === "auto" &&
            !attemptedScans.current.has(currentSection);
          const requestScan =
            sourceMode === "image" ||
            (shouldCheck &&
              (digital.needsRecognition ||
                (digital.charCount < 100 &&
                  (await hasPageSizedImage(
                    acquired.doc,
                    currentSection + 1,
                  ).catch(() => false)))));
          if (cancelled) return;
          if (!scan && requestScan) {
            setPdfReflowMeta({
              usedOcr: false,
              hasDigital,
              hasScan: false,
              scanning: true,
            });
            try {
              const { bytes } = await renderPdfPageToPngBytes(
                acquired.doc,
                currentSection + 1,
              );
              if (cancelled) return;
              attemptedScans.current.add(currentSection);
              const result = await ocrPdfPageBytes(
                bookId,
                currentSection,
                bytes,
              );
              if (cancelled) return;
              if (result.plainText.trim()) scan = result;
              else
                setStatusMessage(
                  tr(
                    "Halaman {0} selesai dibaca, belum ada teks terdeteksi.",
                    currentSection + 1,
                  ),
                );
            } catch {
              if (cancelled) return;
              setStatusMessage(
                tr("Teks pada halaman ini belum dapat dikenali."),
              );
            }
          }
          const reflowed = scan
            ? selectPdfText(digital, scan, sourceMode)
            : digital;
          setPdfReflowMeta({
            usedOcr: reflowed.usedOcr,
            hasDigital,
            hasScan: Boolean(scan),
            scanning: false,
          });
          setSectionPayload({
            index: currentSection,
            href: `page-${currentSection + 1}`,
            html: reflowed.html,
            base_path: "",
            scoped_css: [],
          });
          setLoadingSection(false);
        } catch (err: unknown) {
          if (!cancelled) {
            setSectionError(
              tr("Tampilan teks belum dapat dimuat: {0}", String(err)),
            );
            setLoadingSection(false);
          }
        }
      })();

      return () => {
        cancelled = true;
        releasePdf?.();
      };
    }

    getBookSection(bookId, currentSection)
      .then((payload) => {
        if (!cancelled) {
          setSectionPayload(payload);
          setLoadingSection(false);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setSectionError(tr("Gagal memuat bab: {0}", String(err)));
          setLoadingSection(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [
    bookId,
    currentSection,
    isPdfReflow,
    isReflowable,
    pdfSource,
    sourceMode,
    setStatusMessage,
    protocolOrigin,
  ]);

  const chapterNotes = useMemo(
    () =>
      bookNotes.filter(
        (n) =>
          n.content_format !== "ink_svg" && n.chapter_index === currentSection,
      ),
    [bookNotes, currentSection],
  );

  // Refresh out-of-flow note badge pins whenever scroll/page/highlights change
  const refreshNoteBadges = useCallback(() => {
    if (!isReflowable) {
      setNoteBadges([]);
      return;
    }
    const pins = computeNoteBadgePins(
      resolvedHighlightsRef.current,
      stageRef.current,
    );
    setNoteBadges(pins);
  }, [isReflowable]);

  // Load just the selected local dictionary before running the synchronous
  // pipeline. Highlights must be anchored only after conversion settles.
  const mode = typography.zh_convert;
  const [prepared, setPrepared] = useState<typeof mode>("none");
  useEffect(() => {
    if (!isReflowable || mode === "none") return;
    let live = true;
    void prepareConversion(mode).then(() => {
      if (live) setPrepared(mode);
    }).catch(() => {
      if (live) {
        setPrepared(mode);
        setStatusMessage(tr("Konversi tulisan tidak tersedia. Teks asli ditampilkan."));
      }
    });
    return () => { live = false; };
  }, [mode, isReflowable, setStatusMessage]);

  useLayoutEffect(() => {
    if (mode !== "none" && prepared !== mode) return;
    if (!isReflowable || loadingSection || sectionError || !sectionPayload) {
      return;
    }
    const prose = proseRef.current;
    if (!prose) return;

    runReadingAidsPipeline({
      proseRoot: prose,
      bookId,
      zhConvert: mode,
      textRules,
      textColor: typography.text_color,
      bionicReading: typography.bionic_reading,
      onApplyHighlightsStage: () => {
        const resolved = applyChapterHighlights(prose, chapterNotes);
        resolvedHighlightsRef.current = resolved;

        // Auto-persist self-healed anchor offsets silently so drift is permanently repaired
        for (const entry of resolved) {
          if (entry.healed && entry.anchor) {
            void upsertNote({
              ...entry.note,
              range_json: JSON.stringify(entry.anchor),
              cfi: entry.anchor.cfi_range ?? entry.note.cfi,
              updated_at: new Date().toISOString(),
            });
          }
        }
      },
    });

    const raf = requestAnimationFrame(() => {
      refreshNoteBadges();
      if (pendingHighlightNoteIdRef.current) {
        const id = pendingHighlightNoteIdRef.current;
        const found = resolvedHighlightsRef.current.find(
          (e) => e.note.id === id,
        );
        if (found) {
          pendingHighlightNoteIdRef.current = null;
          revealDomTarget(found.range, true);
        }
      }
    });

    return () => cancelAnimationFrame(raf);
  }, [
    bookId,
    chapterNotes,
    isReflowable,
    loadingSection,
    refreshNoteBadges,
    revealDomTarget,
    sectionError,
    sectionPayload,
    textRules,
    typography.bionic_reading,
    typography.text_color,
    mode,
    prepared,
  ]);

  // Update note badge positions on page turn or scroll
  useEffect(() => {
    const raf = requestAnimationFrame(refreshNoteBadges);
    return () => cancelAnimationFrame(raf);
  }, [currentPage, scrollRatio, stageSize, refreshNoteBadges]);

  // In-Place Paragraph Focus Mode + Zen Card paragraph tracking
  useEffect(() => {
    const prose = proseRef.current;
    if (!prose || !isReflowable || !typography.paragraph_focus) {
      zenBlocksRef.current = [];
      setZenParagraphs([]);
      setZenParagraphIndex(0);
      return;
    }

    const blocks = Array.from(
      prose.querySelectorAll<HTMLElement>("p, blockquote, li"),
    ).filter((b) => (b.textContent ?? "").trim().length > 0);
    zenBlocksRef.current = blocks;
    setZenParagraphs(blocks.map((b) => (b.textContent ?? "").trim()));
    if (blocks.length === 0) {
      setZenParagraphIndex(0);
      return;
    }

    const setActiveBlock = (target: HTMLElement, idx?: number) => {
      blocks.forEach((b) => b.classList.remove("hr-focus-active"));
      target.classList.add("hr-focus-active");
      const resolvedIdx = idx ?? blocks.indexOf(target);
      if (resolvedIdx >= 0) {
        setZenParagraphIndex(resolvedIdx);
      }
    };
    setActiveBlock(blocks[0], 0);

    const onOver = (e: MouseEvent) => {
      const hit = (e.target as HTMLElement | null)?.closest(
        "p, blockquote, li",
      ) as HTMLElement | null;
      if (hit && prose.contains(hit)) {
        const idx = blocks.indexOf(hit);
        if (idx >= 0) setActiveBlock(hit, idx);
      }
    };
    prose.addEventListener("mouseover", onOver);
    return () => {
      prose.removeEventListener("mouseover", onOver);
      blocks.forEach((b) => b.classList.remove("hr-focus-active"));
    };
  }, [isReflowable, sectionPayload, typography.paragraph_focus]);

  const stepZenParagraph = useCallback(
    (delta: number) => {
      const blocks = zenBlocksRef.current;
      if (blocks.length === 0) return;
      setZenParagraphIndex((prev) => {
        const next = Math.max(0, Math.min(blocks.length - 1, prev + delta));
        blocks.forEach((b, i) =>
          b.classList.toggle("hr-focus-active", i === next),
        );
        revealDomTarget(blocks[next], true);
        return next;
      });
    },
    [revealDomTarget],
  );

  // Smooth rAF delta-time Auto-Scroll engine (auto-pauses on hidden tab/selection/popovers & auto-advances chapter)
  useEffect(() => {
    if (!autoScrollActive || !isReflowable) return;
    if (isPaginated) {
      // Auto-Scroll operates smoothly in Continuous Scroll mode
      handlePatchTypography({ view_mode: "scroll" });
      return;
    }

    let rafId = 0;
    let lastTs = performance.now();
    let advancing = false;
    const tick = (now: number) => {
      const dt = Math.min(0.1, (now - lastTs) / 1000);
      lastTs = now;
      const hasActiveSelection = !(window.getSelection()?.isCollapsed ?? true);
      const isPaused =
        document.hidden ||
        hasActiveSelection ||
        Boolean(selectionState) ||
        Boolean(editingNote) ||
        Boolean(footnote) ||
        Boolean(rsvpState);

      const scroller = scrollerRef.current;
      if (scroller && !isPaused && !advancing && !loadingSection) {
        const speed = Math.max(10, typography.auto_scroll_speed || 42);
        const maxTop = scroller.scrollHeight - scroller.clientHeight;
        if (scroller.scrollTop < maxTop - 1) {
          scroller.scrollTop += speed * dt;
        } else if (currentSection < totalUnits - 1) {
          advancing = true;
          goToSection(currentSection + 1, { pageGoal: "start" });
          return;
        } else {
          setAutoScrollActive(false);
          return;
        }
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [
    autoScrollActive,
    currentSection,
    editingNote,
    footnote,
    goToSection,
    handlePatchTypography,
    isPaginated,
    isReflowable,
    loadingSection,
    rsvpState,
    selectionState,
    totalUnits,
    typography.auto_scroll_speed,
  ]);

  // Retain the last settled text anchor across layout-only changes, even when
  // a delayed measurement runs before a pending IPC save has returned.
  const settledAnchor = useRef<{
    section: number; page: number; xpath: string; snippet: string | null;
  } | null>(null);

  // Recompute total column/spread count & execute pending jump (XPath / anchor / search / end-of-chapter)
  useLayoutEffect(() => {
    if (!isReflowable || loadingSection || sectionError || !sectionPayload) {
      return;
    }

    const measureAndPosition = () => {
      const scroller = scrollerRef.current;
      const prose = proseRef.current;
      if (!scroller || !prose) return;

      let computedTotalPages = 1;
      if (isPaginated) {
        const approxCols = measureContentColumnCount(
          scroller,
          prose,
          pageMetrics.colStep,
          pageMetrics.colGap,
        );
        if (isDouble) {
          computedTotalPages = Math.max(1, Math.ceil(approxCols / 2));
          setNeedsTailSpacer(approxCols % 2 === 1);
        } else {
          computedTotalPages = approxCols;
          setNeedsTailSpacer(false);
        }
        setTotalPages(computedTotalPages);
      } else {
        setTotalPages(1);
        setCurrentPage(0);
        setNeedsTailSpacer(false);
      }

      setPositionedSection(sectionPayload);
      if (pendingSearchRef.current) {
        const { query, occurrence } = pendingSearchRef.current;
        pendingSearchRef.current = null;
        const range = applyAntiDriftSearchHighlight(prose, query, occurrence);
        if (range) {
          revealDomTarget(range, false);
          return;
        }
      } else if (activeSearchQuery) {
        applyAntiDriftSearchHighlight(prose, activeSearchQuery, 0);
      }

      if (pendingAnchorRef.current) {
        const frag = pendingAnchorRef.current;
        pendingAnchorRef.current = null;
        const el = findAnchorElement(frag);
        if (el) {
          revealDomTarget(el, false);
          return;
        }
      }

      const previous = settledAnchor.current;
      if (previous && previous.section === currentSection &&
          !pendingPageGoalRef.current && !pendingRestoreXPathRef.current &&
          resumePageRef.current === null && returnTop.current === null && !peek.current) {
        pendingRestoreXPathRef.current = previous.xpath;
        excerptRef.current = previous.snippet;
        resumePageRef.current = previous.page;
      }
      const savedPage = resumePageRef.current;
      const block = resolveXPath(pendingRestoreXPathRef.current, prose);
      const exact = resumeRange(block, excerptRef.current);
      const anchor = exact ?? block;
      excerptRef.current = null;
      const savedTop = returnTop.current;
      returnTop.current = null;
      if (resumeNotice && anchor && typeof Highlight !== "undefined" && CSS.highlights) {
        const mark = exact ?? document.createRange();
        if (!exact && block) mark.selectNodeContents(block);
        CSS.highlights.set("hr-resume", new Highlight(mark));
      }
      const goal = pendingPageGoalRef.current;
      resumePageRef.current = null;
      pendingRestoreXPathRef.current = null;
      pendingPageGoalRef.current = null;

      if (isPaginated) {
        let finalIdx = Math.min(currentPage, computedTotalPages - 1);
        if (savedPage !== null || anchor) {
          finalIdx = resumePageIndex(
            savedPage ?? 1,
            computedTotalPages,
            anchor,
            scroller,
            pageMetrics.stride,
            isRtl,
          );
        } else if (goal === "end") {
          finalIdx = computedTotalPages - 1;
        } else if (goal === "start") {
          finalIdx = 0;
        }
        const targetLeft = isRtl
          ? -(finalIdx * pageMetrics.stride)
          : finalIdx * pageMetrics.stride;
        scroller.scrollLeft = targetLeft;
        scroller.scrollTop = 0;
        setCurrentPage(finalIdx);
      } else if (anchor || savedTop !== null) {
        if (savedTop !== null) scroller.scrollTop = savedTop;
        else if (anchor) revealDomTarget(anchor, false);
        const range = scroller.scrollHeight - scroller.clientHeight;
        setScrollRatio(range > 0 ? scroller.scrollTop / range : 1);
      } else if (goal === "start") {
        scroller.scrollTop = 0;
        setScrollRatio(0);
      }
    };

    const raf1 = requestAnimationFrame(() => {
      measureAndPosition();
    });

    const proseEl = proseRef.current;
    const imgs = proseEl ? Array.from(proseEl.querySelectorAll("img")) : [];
    const onImgLoad = () => {
      requestAnimationFrame(() => {
        const scroller = scrollerRef.current;
        const prose = proseRef.current;
        if (!scroller || !prose || !isPaginated) return;
        const approxCols = measureContentColumnCount(
          scroller,
          prose,
          pageMetrics.colStep,
          pageMetrics.colGap,
        );
        const pages = isDouble
          ? Math.max(1, Math.ceil(approxCols / 2))
          : approxCols;
        setTotalPages(pages);
        if (isDouble) setNeedsTailSpacer(approxCols % 2 === 1);
      });
    };
    imgs.forEach((img) => {
      if (!img.complete) img.addEventListener("load", onImgLoad);
    });

    return () => {
      cancelAnimationFrame(raf1);
      imgs.forEach((img) => img.removeEventListener("load", onImgLoad));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    isReflowable,
    loadingSection,
    sectionError,
    sectionPayload,
    isPaginated,
    isDouble,
    isRtl,
    pageMetrics.colGap,
    pageMetrics.colStep,
    pageMetrics.stride,
    pageMetrics.viewportHeight,
    typography.font_family,
    typography.sub_font_family,
    typography.font_size_px,
    typography.line_height,
    typography.letter_spacing_px,
    typography.paragraph_spacing_px,
    typography.text_align,
    typography.direction,
    typography.bold_text,
    typography.italic_text,
    typography.paragraph_indent,
  ]);

  // Compute live byte-weighted progress ratio
  const intraSectionRatio = useMemo(() => {
    if (!isReflowable) return 1;
    if (isPaginated) {
      if (totalPages <= 1) return 1;
      return currentPage / (totalPages - 1);
    }
    return scrollRatio;
  }, [currentPage, isPaginated, isReflowable, scrollRatio, totalPages]);

  const computedProgressPct = useMemo(() => {
    // The same physical PDF page has the same percentage in both renderers.
    if (isPdf) return Number((((currentSection + 1) / totalUnits) * 100).toFixed(2));
    if (isReflowable && session.sections.length > 0) {
      return calculateByteWeightedProgress(
        session.sections,
        currentSection,
        intraSectionRatio,
      );
    }
    if (totalUnits <= 1) return 100;
    return Number((((currentSection + 1) / totalUnits) * 100).toFixed(1));
  }, [
    currentSection,
    intraSectionRatio,
    isPdf,
    isReflowable,
    session.sections,
    totalUnits,
  ]);

  useLayoutEffect(() => {
    return () => {
      void readingProgress.flush(bookId);
      if (peek.current) setTabSection(bookId, peek.current.sectionIndex);
    };
  }, [bookId, setTabSection]);

  const resumeReady = isReflowable
    ? positionedSection != null && positionedSection === sectionPayload
    : !isPdf || Boolean(pdfPageCount);
  const readingReady = resumeReady && (!isReflowable ||
    (!loadingSection && !sectionError && sectionPayload?.index === currentSection));
  const focus = useFocusSession(tab,sessionSeconds,bookNotes,readingReady&&!suspended);
  const trackerMode = suspended || focus.panel || quoteCard || !readingReady || inspectorOpen ||
    (isMobile && tocOpen) ? "paused"
    : editingNote || inkActive ? "study"
    : readAloudPlaying ? "listening"
    : rsvpState ? (rsvpPlaying ? "automatic" : "paused")
    : autoScrollActive ? "automatic" : "reading";
  useEffect(() => {
    trackerRef.current?.setMode(trackerMode);
  }, [trackerMode]);

  const previousPage = useRef<{section:number; page:number} | null>(null);
  useEffect(() => {
    if (!readingReady || pendingJump || returnBanner) return;
    const page = isPaginated ? currentPage : currentSection;
    const prior = previousPage.current;
    previousPage.current = {section: currentSection, page};
    if (prior && (!isReflowable || isPaginated)) {
      const step = isPdf || !isReflowable
        ? currentSection - prior.section
        : currentSection===prior.section ? page-prior.page
        : currentSection===prior.section+1 && page===0 ? 1 : 0;
      const subpage = isPdfReflow && currentSection===prior.section ? page-prior.page : 0;
      if (Math.abs(step)===1 || Math.abs(subpage)===1) {
        trackerRef.current?.pageTurn();
        if ((step===1 || subpage===1) && focus.active) focus.advance();
      }
    }
    if (trackerRef.current) trackerRef.current.layout = [isReflowable ? "text" : "page",isPaginated,typography.font_size_px,window.innerWidth,window.innerHeight].join("-");
    const nextEta = trackerRef.current?.updateProgressPct(computedProgressPct);
    if (nextEta !== undefined) setEtaMinutes(nextEta);
  }, [readingReady, pendingJump, returnBanner, currentPage, currentSection,
    typography.font_size_px, isPaginated, isReflowable, isPdf, isPdfReflow, computedProgressPct]);

  useEffect(() => {
    if (!resumeNotice) return;
    const dismiss = () => {
      CSS.highlights?.delete("hr-resume");
      setResumeNotice(null);
    };
    const timer = resumeReady ? window.setTimeout(dismiss, 4200) : undefined;
    const events = ["pointerdown", "keydown", "wheel"];
    events.forEach((key) => window.addEventListener(key, dismiss, { passive: true }));
    return () => {
      window.clearTimeout(timer);
      events.forEach((key) => window.removeEventListener(key, dismiss));
    };
  }, [resumeNotice, resumeReady]);
  useEffect(() => () => { CSS.highlights?.delete("hr-resume"); }, []);

  useLayoutEffect(() => {
    if (returnBanner || pendingJump || (isPdf && !pdfPageCount)) return;
    // Ignore the temporary first page while the new chapter is loading.
    if (
      isReflowable &&
      (loadingSection ||
        sectionError ||
        !sectionPayload ||
        sectionPayload.index !== currentSection ||
        positionedSection !== sectionPayload ||
        paperTurn?.dragging)
    ) return;

    const secInfo = session.sections[currentSection];
    const scroller = scrollerRef.current;
    const prose = proseRef.current;
    readingProgress.schedule(bookId, () => {
      let xpath: string | null = null;
      let cfi: string | null = null;
      let snippet: string | null = null;

      // During a slide the DOM may still show the preceding page.
      const expectedLeft = currentPage * pageMetrics.stride;
      const settled =
        !isPaginated ||
        (scroller && Math.abs(Math.abs(scroller.scrollLeft) - expectedLeft) < 2);
      if (isReflowable && scroller && prose && settled) {
        const visible = findFirstVisibleBlock(
          scroller,
          prose,
          typography.view_mode,
        );
        if (visible) {
          xpath = visible.xpath;
          snippet = visible.snippet;
          settledAnchor.current = {
            section: currentSection, page: currentPage + 1, xpath, snippet,
          };
          cfi = buildLocationCfi(
            currentSection,
            visible.xpath,
            currentPage + 1,
          );
        } else {
          cfi = buildLocationCfi(currentSection, "/root", currentPage + 1);
        }
      }

      return {
        book_id: bookId,
        user_id: null,
        cfi,
        xpath,
        chapter_index: currentSection,
        chapter_href: secInfo?.href ?? null,
        chapter_title: secInfo?.title ?? tr("Bagian {0}", currentSection + 1),
        percentage: computedProgressPct,
        page: isPaginated ? currentPage + 1 : currentSection + 1,
        snippet_text: snippet,
        device_id: null,
        updated_at: new Date().toISOString(),
      };
    });
  }, [
    isPdf,
    pdfPageCount,
    returnBanner,
    pendingJump,
    positionedSection,
    pageMetrics.stride,
    scrollRatio,
    bookId,
    computedProgressPct,
    currentPage,
    currentSection,
    isPaginated,
    isReflowable,
    loadingSection,
    sectionError,
    sectionPayload,
    paperTurn,
    session.sections,
    typography.view_mode,
  ]);

  // Check if current location already has a structural bookmark
  const currentLocationBookmark = useMemo(() => {
    const pageNum = isPaginated ? currentPage + 1 : currentSection + 1;
    return (
      bookBookmarks.find(
        (b) =>
          b.chapter_index === currentSection &&
          (b.page === pageNum ||
            Math.abs(b.percentage - computedProgressPct) < 0.15),
      ) ?? null
    );
  }, [
    bookBookmarks,
    computedProgressPct,
    currentPage,
    currentSection,
    isPaginated,
  ]);

  const handleToggleBookmark = useCallback(async () => {
    if (currentLocationBookmark) {
      await deleteBookmark(currentLocationBookmark.id);
      setBookBookmarks((prev) =>
        prev.filter((b) => b.id !== currentLocationBookmark.id),
      );
      bookmarkFeedback();
      setStatusMessage(tr("Bookmark dihapus."));
      return;
    }

    let xpath: string | null = null;
    let cfi: string | null = null;
    let snippet = "";
    if (isReflowable && scrollerRef.current && proseRef.current) {
      const visible = findFirstVisibleBlock(
        scrollerRef.current,
        proseRef.current,
        typography.view_mode,
      );
      if (visible) {
        xpath = visible.xpath;
        snippet = visible.snippet;
        cfi = buildLocationCfi(currentSection, visible.xpath, currentPage + 1);
      }
    }

    const chapterTitle =
      session.sections[currentSection]?.title ??
      tr("Bagian {0}", currentSection + 1);
    const now = new Date().toISOString();
    const created = await createBookmark({
      id: "",
      book_id: bookId,
      user_id: null,
      cfi,
      xpath,
      label: snippet ? snippet.slice(0, 84) : chapterTitle,
      chapter_title: chapterTitle,
      chapter_index: currentSection,
      page: isPaginated ? currentPage + 1 : currentSection + 1,
      percentage: computedProgressPct,
      created_at: now,
      updated_at: now,
      deleted_at: null,
    });
    setBookBookmarks((prev) => {
      const exists = prev.some((b) => b.id === created.id);
      return exists ? prev : [created, ...prev];
    });
    bookmarkFeedback();
    setStatusMessage(tr("Bookmark ditambahkan."));
  }, [
    bookId,
    computedProgressPct,
    currentLocationBookmark,
    currentPage,
    currentSection,
    isPaginated,
    isReflowable,
    session.sections,
    setStatusMessage,
    typography.view_mode,
  ]);

  const openWebSearch = useCallback(
    (query: string) => {
      const clean = query.trim();
      if (!clean) return;
      const template =
        effectiveWebSearchUrl?.trim() ||
        "https://www.google.com/search?q={query}";
      const url = template.includes("{query}")
        ? template.replace("{query}", encodeURIComponent(clean))
        : `${template}${encodeURIComponent(clean)}`;
      void launchSearch(url).catch((e) =>
        useYomiriStore.getState().setStatusMessage(String(e)),
      );
    },
    [effectiveWebSearchUrl],
  );

  // Save a highlight/note from the active selection (Reflowable or PDF) with single-flight lock
  const persistSelectionAsNote = useCallback(
    async (
      sel: ActiveSelectionState,
      style: HighlightStyle,
      colorHex: string,
      openEditorAfter: boolean,
    ) => {
      if (savingSelectionRef.current) return;
      savingSelectionRef.current = true;
      try {
        const chapterIdx =
          sel.mode === "pdf"
            ? (sel.pageIndex ?? currentSection)
            : currentSection;
        const chapterTitle =
          sel.mode === "pdf"
            ? tr("Halaman {0}", chapterIdx + 1)
            : (session.sections[chapterIdx]?.title ??
              tr("Bagian {0}", chapterIdx + 1));
        const rangeJson =
          sel.mode === "pdf"
            ? JSON.stringify(sel.pdfRange)
            : JSON.stringify(sel.textAnchor);
        const now = new Date().toISOString();

        const saved = await upsertNote({
          id: "",
          book_id: bookId,
          user_id: null,
          chapter_title: chapterTitle,
          chapter_index: chapterIdx,
          quote_text: sel.anchor.text,
          cfi: sel.textAnchor?.cfi_range ?? null,
          range_json: rangeJson,
          note_content: "",
          content_format: "text",
          percentage: computedProgressPct,
          highlight_style: style,
          color_hex: colorHex,
          tags: [],
          created_at: now,
          updated_at: now,
          deleted_at: null,
        });

        window.getSelection()?.removeAllRanges();
        setSelectionState(null);
        setBookNotes((prev) => [...prev, saved]);
        if (openEditorAfter) {
          setEditingNote(saved);
          setInspectorOpen(false);
        } else {
          setStatusMessage(tr("Sorotan disimpan."));
        }
      } finally {
        savingSelectionRef.current = false;
      }
    },
    [
      bookId,
      computedProgressPct,
      currentSection,
      session.sections,
      setStatusMessage,
    ],
  );

  // Reflowable prose text selection handler
  const handleProseMouseUp = useCallback(() => {
    if (!isReflowable || !proseRef.current) return;
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) return;

    const text = sel.toString().trim();
    if (!text) return;

    const range = sel.getRangeAt(0);
    if (!proseRef.current.contains(range.commonAncestorContainer)) return;

    const textAnchor = captureTextAnchor(
      range,
      proseRef.current,
      currentSection,
    );
    if (!textAnchor) return;

    const rect = range.getBoundingClientRect();
    const selPayload: ActiveSelectionState = {
      mode: "reflowable",
      anchor: {
        text,
        rect: {
          left: rect.left,
          top: rect.top,
          bottom: rect.bottom,
          width: rect.width,
        },
      },
      textAnchor,
    };

    if (typography.select_action === "copy") {
      void navigator.clipboard.writeText(text);
      setStatusMessage(tr("Teks disalin ke clipboard."));
      return;
    }
    if (typography.select_action === "highlight") {
      void persistSelectionAsNote(selPayload, "background", "#FEF3CD", false);
      return;
    }
    if (typography.select_action === "note") {
      void persistSelectionAsNote(selPayload, "background", "#FEF3CD", true);
      return;
    }
    if (typography.select_action === "search") {
      openWebSearch(text);
      window.getSelection()?.removeAllRanges();
      return;
    }

    setFootnote(null);
    setOverlapPicker(null);
    setSelectionState(selPayload);
  }, [
    currentSection,
    isReflowable,
    openWebSearch,
    persistSelectionAsNote,
    setStatusMessage,
    typography.select_action,
  ]);

  // PDF text selection handler
  const handlePdfTextSelected = useCallback(
    (payload: PdfSelectionPayload) => {
      const selPayload: ActiveSelectionState = {
        mode: "pdf",
        anchor: { text: payload.text, rect: payload.rect },
        pdfRange: payload.pdfRange,
        pageIndex: payload.pageIndex,
      };
      if (typography.select_action === "copy") {
        void navigator.clipboard.writeText(payload.text);
        setStatusMessage(tr("Teks PDF disalin."));
        return;
      }
      if (typography.select_action === "highlight") {
        void persistSelectionAsNote(selPayload, "background", "#FEF3CD", false);
        return;
      }
      if (typography.select_action === "note") {
        void persistSelectionAsNote(selPayload, "background", "#FEF3CD", true);
        return;
      }
      if (typography.select_action === "search") {
        openWebSearch(payload.text);
        return;
      }
      setSelectionState(selPayload);
    },
    [
      openWebSearch,
      persistSelectionAsNote,
      setStatusMessage,
      typography.select_action,
    ],
  );

  const refreshReadAloudVoices = useCallback(async () => {
    const list = await discoverLocalVoices();
    readAloudVoicesRef.current = list;
    setReadAloudVoices(list);
  }, []);

  // Phase 5: Read Aloud controller lifecycle, voice discovery & sleep countdown
  useEffect(() => {
    const ctrl = new OfflineSpeechController();
    speechCtrlRef.current = ctrl;
    void refreshReadAloudVoices();
    const onUnload = () => ctrl.stop();
    window.addEventListener("beforeunload", onUnload);
    return () => {
      window.removeEventListener("beforeunload", onUnload);
      ctrl.stop();
      clearReadAloudHighlight();
    };
  }, [refreshReadAloudVoices]);

  useEffect(() => {
    sleepModeRef.current = sleepMode;
    if (sleepMode === "off" || sleepMode === "chapter") {
      sleepDeadlineRef.current = null;
      setSleepRemainingSec(null);
      return;
    }
    const mins = Number(sleepMode);
    if (!Number.isFinite(mins) || mins <= 0) return;
    sleepDeadlineRef.current = Date.now() + mins * 60_000;
    setSleepRemainingSec(mins * 60);
    const timer = window.setInterval(() => {
      if (!sleepDeadlineRef.current) {
        setSleepRemainingSec(null);
        return;
      }
      const rem = Math.max(
        0,
        Math.ceil((sleepDeadlineRef.current - Date.now()) / 1000),
      );
      setSleepRemainingSec(rem);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [sleepMode]);

  useEffect(() => {
    readAloudRateRef.current = readAloudRate;
  }, [readAloudRate]);

  useEffect(() => {
    readAloudVoiceRef.current = readAloudVoiceUri;
  }, [readAloudVoiceUri]);

  const stopReadAloud = useCallback(() => {
    readAloudPendingContinueRef.current = false;
    readAloudEmptySkipsRef.current = 0;
    speechCtrlRef.current?.stop();
    clearReadAloudHighlight();
    setReadAloudPlaying(false);
    setReadAloudOpen(false);
  }, []);

  // Stop speech cleanly when switching books
  useEffect(() => {
    stopReadAloud();
    setDictLookup(null);
  }, [bookId, stopReadAloud]);

  const speakSegmentAt = useCallback(
    (idx: number) => {
      const segs = readAloudSegmentsRef.current;
      if (idx < 0 || idx >= segs.length) {
        clearReadAloudHighlight();
        setReadAloudPlaying(false);
        return;
      }
      const seg = segs[idx];
      setReadAloudIndex(idx);
      setReadAloudActiveText(seg.spokenText);
      setReadAloudPlaying(true);
      setReadAloudHighlight(seg.range);

      // Keep spoken sentence visible in viewport (paginated or scroll)
      if (seg.range && scrollerRef.current) {
        const rect = seg.range.getBoundingClientRect();
        const vp = scrollerRef.current.getBoundingClientRect();
        if (isPaginated) {
          if (rect.right < vp.left + 8 || rect.left > vp.right - 8) {
            const relLeft =
              rect.left - vp.left + scrollerRef.current.scrollLeft;
            const stride = Math.max(scrollerRef.current.clientWidth, 1);
            const targetP = Math.max(0, Math.floor(relLeft / stride));
            if (targetP !== currentPage) {
              setCurrentPage(targetP);
              scrollerRef.current.scrollLeft = targetP * stride;
            }
          }
        } else if (
          rect.top < vp.top + vp.height * 0.14 ||
          rect.bottom > vp.bottom - vp.height * 0.18
        ) {
          const targetTop =
            scrollerRef.current.scrollTop +
            (rect.top - vp.top) -
            vp.height * 0.35;
          scrollerRef.current.scrollTo({
            top: Math.max(0, targetTop),
            behavior: "smooth",
          });
        }
      }

      speechCtrlRef.current?.speakText({
        text: seg.spokenText,
        rate: readAloudRateRef.current,
        voiceUri: readAloudVoiceRef.current,
        langHint: session.metadata.language || "id-ID",
        availableVoices: readAloudVoicesRef.current,
        onFinished: () => {
          // Soft stop if sleep timer expired during this sentence
          if (
            sleepDeadlineRef.current !== null &&
            Date.now() >= sleepDeadlineRef.current
          ) {
            sleepDeadlineRef.current = null;
            setSleepMode("off");
            setReadAloudPlaying(false);
            setStatusMessage(tr("Waktu tidur tercapai. Baca suara dijeda."));
            return;
          }
          if (idx + 1 < readAloudSegmentsRef.current.length) {
            speakSegmentAt(idx + 1);
            return;
          }
          // End of section / page
          if (sleepModeRef.current === "chapter") {
            setSleepMode("off");
            setReadAloudPlaying(false);
            setStatusMessage(tr("Selesai membacakan bab ini."));
            return;
          }
          if (currentSection < totalUnits - 1) {
            readAloudPendingContinueRef.current = true;
            setTabSection(bookId, currentSection + 1);
          } else {
            clearReadAloudHighlight();
            setReadAloudPlaying(false);
            setStatusMessage(tr("Selesai membacakan buku."));
          }
        },
        onError: (msg) => {
          setReadAloudPlaying(false);
          setStatusMessage(msg);
        },
      });
    },
    [
      bookId,
      currentPage,
      currentSection,
      isPaginated,
      session.metadata.language,
      setStatusMessage,
      setTabSection,
      totalUnits,
    ],
  );

  const buildAndStartReadAloud = useCallback(
    async (startFromText?: string | null) => {
      const lang = session.metadata.language || "id";
      let segments: ReadAloudSegment[] = [];

      if (isReflowable && proseRef.current) {
        segments = extractProseReadAloudSegments(proseRef.current, lang);
      } else if (isPdf) {
        try {
          const cachedOcr = await getOcrPage(bookId, currentSection).catch(
            () => null,
          );
          if (cachedOcr?.plainText.trim()) {
            segments = extractPlainTextReadAloudSegments(
              cachedOcr.plainText,
              lang,
            );
          } else {
            const { acquirePdfDocument } = await import("../../lib/pdfDocumentCache");
            const acquired = await acquirePdfDocument(bookId, protocolOrigin);
            try {
              const page = await acquired.doc.getPage(currentSection + 1);
              const content = await page.getTextContent();
              const rawText = (content.items as { str?: string }[])
                .map((it) => it.str ?? "")
                .join(" ");
              segments = extractPlainTextReadAloudSegments(rawText, lang);
            } finally {
              acquired.release();
            }
          }
        } catch {
          segments = [];
        }
      }

      if (segments.length === 0) {
        if (
          readAloudPendingContinueRef.current &&
          readAloudEmptySkipsRef.current < 5 &&
          currentSection < totalUnits - 1
        ) {
          readAloudEmptySkipsRef.current += 1;
          setTabSection(bookId, currentSection + 1);
          return;
        }
        readAloudPendingContinueRef.current = false;
        setReadAloudPlaying(false);
        setStatusMessage(
          tr("Belum ada teks yang dapat dibacakan pada halaman ini."),
        );
        return;
      }

      readAloudEmptySkipsRef.current = 0;
      readAloudPendingContinueRef.current = false;
      readAloudSegmentsRef.current = segments;
      setReadAloudTotal(segments.length);
      setReadAloudOpen(true);

      const initialIdx = findInitialSegmentIndex(
        segments,
        scrollerRef.current,
        startFromText,
      );
      speakSegmentAt(initialIdx);
    },
    [
      bookId,
      currentSection,
      isPdf,
      isReflowable,
      protocolOrigin,
      session.metadata.language,
      setStatusMessage,
      setTabSection,
      speakSegmentAt,
      totalUnits,
    ],
  );

  // Auto-continue Read Aloud after chapter/page finishes loading
  useEffect(() => {
    if (!readAloudPendingContinueRef.current) return;
    if (isReflowable && (loadingSection || !sectionPayload)) return;
    const t = window.setTimeout(() => {
      if (readAloudPendingContinueRef.current) {
        void buildAndStartReadAloud(null);
      }
    }, 180);
    return () => window.clearTimeout(t);
  }, [
    buildAndStartReadAloud,
    currentSection,
    isReflowable,
    loadingSection,
    sectionPayload,
  ]);

  const handleToggleReadAloud = useCallback(() => {
    if (!readAloudOpen) {
      void buildAndStartReadAloud(null);
      return;
    }
    if (readAloudPlaying) {
      speechCtrlRef.current?.stop();
      setReadAloudPlaying(false);
    } else if (readAloudSegmentsRef.current.length > 0) {
      speakSegmentAt(readAloudIndex);
    } else {
      void buildAndStartReadAloud(null);
    }
  }, [
    buildAndStartReadAloud,
    readAloudIndex,
    readAloudOpen,
    readAloudPlaying,
    speakSegmentAt,
  ]);

  // Keyboard shortcuts: Page stepping + Search + Bookmark + Read Aloud + Escape dismiss
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (focus.panel) return;
      if (eventMatchesAction(e, "reader_search", userShortcuts)) {
        e.preventDefault();
        setTocOpen(true);
        setLeftTab("search");
        requestAnimationFrame(() => searchInputRef.current?.focus());
        return;
      }
      if (eventMatchesAction(e, "reader_bookmark", userShortcuts)) {
        e.preventDefault();
        void handleToggleBookmark();
        return;
      }
      if (eventMatchesAction(e, "reader_read_aloud", userShortcuts)) {
        e.preventDefault();
        handleToggleReadAloud();
        return;
      }
      if (eventMatchesAction(e, "reader_exit", userShortcuts)) {
        setSelectionState(null);
        setFootnote(null);
        setOverlapPicker(null);
        setDictLookup(null);
        if (typography.paragraph_focus && typography.paragraph_focus_zen_card) {
          handlePatchTypography({ paragraph_focus_zen_card: false });
        }
      }

      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        return;
      }

      if (rsvpState) return;

      if (
        isReflowable &&
        typography.paragraph_focus &&
        typography.paragraph_focus_zen_card &&
        zenParagraphs.length > 0
      ) {
        if (e.key === "ArrowDown" || e.key === "ArrowRight" || e.key === " ") {
          e.preventDefault();
          stepZenParagraph(1);
          return;
        }
        if (e.key === "ArrowUp" || e.key === "ArrowLeft") {
          e.preventDefault();
          stepZenParagraph(-1);
          return;
        }
      }

      if (eventMatchesAction(e, "reader_next_page", userShortcuts)) {
        if (e.key === " " && !isPaginated) return;
        e.preventDefault();
        if (isRtl && e.key === "ArrowRight") {
          prevStep();
        } else {
          nextStep();
        }
      } else if (eventMatchesAction(e, "reader_prev_page", userShortcuts)) {
        if (e.key === " " && !isPaginated) return;
        e.preventDefault();
        if (isRtl && e.key === "ArrowLeft") {
          nextStep();
        } else {
          prevStep();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    focus.panel,
    handlePatchTypography,
    handleToggleBookmark,
    handleToggleReadAloud,
    isPaginated,
    isReflowable,
    isRtl,
    nextStep,
    prevStep,
    rsvpState,
    stepZenParagraph,
    typography.paragraph_focus,
    typography.paragraph_focus_zen_card,
    userShortcuts,
    zenParagraphs.length,
  ]);

  // Debounced full-text in-book search via Rust backend (includes FTS5 OCR results for PDF/Comic/DjVu)
  useEffect(() => {
    if (leftTab !== "search") return;
    const trimmed = searchInput.trim();
    if (trimmed.length < 2) {
      setSearchResults([]);
      setSearching(false);
      if (!trimmed) {
        setActiveSearchQuery("");
        clearAntiDriftSearchHighlight();
      }
      return;
    }

    let cancelled = false;
    setSearching(true);
    const timer = window.setTimeout(() => {
      searchInBook(bookId, trimmed, 100)
        .then((matches) => {
          if (!cancelled) {
            setSearchResults(matches);
            setSearching(false);
          }
        })
        .catch(() => {
          if (!cancelled) {
            setSearchResults([]);
            setSearching(false);
          }
        });
    }, 240);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [bookId, isReflowable, leftTab, searchInput]);

  // Handle clicking inside EPUB/HTML prose: Footnote Popover > Internal Link > Highlight Hit-Test > Edge Turn
  const handleProseClick = useCallback(
    (e: React.MouseEvent<HTMLElement>) => {
      setSelectionState(null);

      const targetEl = e.target as HTMLElement | null;
      const anchor = targetEl?.closest("a[href]");
      if (anchor && proseRef.current) {
        const rawHref = anchor.getAttribute("href");
        if (!rawHref) return;

        if (rawHref.startsWith("http://") || rawHref.startsWith("https://")) {
          e.preventDefault();
          return;
        }

        e.preventDefault();
        void tryExtractFootnote(
          targetEl as Element,
          proseRef.current,
          bookId,
          currentSection,
          sectionPayload?.href ?? "",
          session.sections,
        ).then((extracted) => {
          if (extracted) {
            setFootnote(extracted);
            return;
          }
          const resolved = resolveInternalLink(
            currentSection,
            sectionPayload?.href ?? "",
            rawHref,
            session.sections,
          );
          if (resolved) {
            goToSection(resolved.sectionIndex, {
              pageGoal: "start",
              anchor: resolved.fragment,
              recordReturn: true,
            });
          }
        });
        return;
      }

      setFootnote(null);

      // Ignore click if user just finished dragging a text selection
      const sel = window.getSelection()?.toString();
      if (sel && sel.length > 0) return;

      // Hit-test active zero-DOM CSS.highlights (disambiguate overlapping highlights when > 1)
      const hits = hitTestHighlights(
        resolvedHighlightsRef.current,
        e.clientX,
        e.clientY,
      );
      if (hits.length > 1) {
        setOverlapPicker({
          x: e.clientX,
          y: e.clientY,
          notes: hits.map((h) => h.note),
        });
        return;
      }
      if (hits.length === 1) {
        setOverlapPicker(null);
        setEditingNote(hits[0].note);
        setInspectorOpen(false);
        return;
      }
      setOverlapPicker(null);

      // Subtle left/right edge click / mobile 3-zone tap turning + center chrome toggle
      if (!isPaginated || !stageRef.current) {
        if (isMobile) setMobileChromeVisible((v) => !v);
        return;
      }
      const rect = stageRef.current.getBoundingClientRect();
      const relX = (e.clientX - rect.left) / Math.max(rect.width, 1);
      const edge = isMobile ? 0.26 : 0.14;
      if (relX < edge) {
        if (isRtl) nextStep();
        else prevStep();
      } else if (relX > 1 - edge) {
        if (isRtl) prevStep();
        else nextStep();
      } else if (isMobile) {
        setMobileChromeVisible((v) => !v);
      }
    },
    [
      bookId,
      currentSection,
      goToSection,
      isMobile,
      isPaginated,
      isRtl,
      nextStep,
      prevStep,
      sectionPayload?.href,
      session.sections,
    ],
  );

  // Mobile touch selection support (Android WebView fires `selectionchange` on long-press drag)
  useEffect(() => {
    if (!isMobile || !isReflowable) return;
    let timer: number | null = null;
    const onSelChange = () => {
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const sel = window.getSelection();
        if (!sel || sel.isCollapsed || sel.rangeCount === 0) return;
        handleProseMouseUp();
      }, 280);
    };
    document.addEventListener("selectionchange", onSelChange);
    return () => {
      if (timer !== null) window.clearTimeout(timer);
      document.removeEventListener("selectionchange", onSelChange);
    };
  }, [handleProseMouseUp, isMobile, isReflowable]);

  useLayoutEffect(() => {
    paperTurnIdRef.current++;
    setPaperTurn(null);
    cancelAnimRef.current?.();
  }, [
    bookId,
    currentSection,
    isPaginated,
    isRtl,
    pageTurnMode,
    stageSize.width,
    stageSize.height,
    sectionPayload,
  ]);

  const pageSwipe = usePageSwipe({
    enabled: isPaginated && !loadingSection && !sectionError,
    pageKey: [
      bookId,
      currentSection,
      currentPage,
      stageSize.width,
      stageSize.height,
    ].join(":"),
    rtl: isRtl,
    motion: pageTurnMode,
    canStep: (delta) =>
      !paperTurn &&
      (delta > 0
        ? currentPage < totalPages - 1 || currentSection < totalUnits - 1
        : currentPage > 0 || currentSection > 0),
    step: (delta) => {
      const target = currentPage + delta;
      if (target >= 0 && target < totalPages) {
        scrollToPageIndex(target, false);
      } else if (delta > 0) nextStep();
      else prevStep();
    },
    startCurl: (delta, progress) => {
      const target = currentPage + delta;
      const scroller = scrollerRef.current;
      if (!scroller || target < 0 || target >= totalPages) return false;
      cancelAnimRef.current?.();
      dragProgressRef.current = progress;
      return launchPaperCurl({
        direction: delta > 0 ? "next" : "prev",
        fromPage: currentPage,
        targetPage: target,
        fromScrollLeft: scroller.scrollLeft,
        toScrollLeft: (isRtl ? -1 : 1) * target * pageMetrics.stride,
        initialProgress: progress,
        dragging: true,
      });
    },
    updateCurl: (p) => {
      dragProgressRef.current = p;
    },
    settleCurl: (commit, progress) => {
      if (pageTurnSoundEnabled && commit) {
        paperSound.playTurn({
          direction: paperTurn?.direction === "prev" ? "backward" : "forward",
          volume: pageTurnSoundVolume,
          intensity: 0.9,
        });
      }
      // Reuse the mounted slices and settle from the last finger position.
      setPaperTurn(
        (old) =>
          old && {
            ...old,
            initialProgress: progress,
            dragging: false,
            cancelBack: !commit,
          },
      );
    },
  });

  // Debounced mouse wheel page turning in paginated mode
  const handlePaginatedWheel = useCallback(
    (e: React.WheelEvent<HTMLDivElement>) => {
      if (!isPaginated) return;
      const delta =
        Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      if (Math.abs(delta) < 12) return;
      e.preventDefault();

      const now = performance.now();
      if (now - lastWheelTurnRef.current < 150) return;
      lastWheelTurnRef.current = now;

      if (delta > 0) {
        nextStep();
      } else {
        prevStep();
      }
    },
    [isPaginated, nextStep, prevStep],
  );

  const handleScrollContainerScroll = useCallback(() => {
    if (isPaginated || !scrollerRef.current) return;
    const el = scrollerRef.current;
    const maxScroll = Math.max(el.scrollHeight - el.clientHeight, 0);
    if (maxScroll <= 0) {
      setScrollRatio(1);
    } else {
      setScrollRatio(Math.min(1, Math.max(0, el.scrollTop / maxScroll)));
    }
  }, [isPaginated]);

  const [activeTocId, setActiveTocId] = useState<string | null>(null);
  const [liveTocId, setLiveTocId] = useState<string | null>(null);

  const handleSelectTocNode = useCallback(
    (node: TocNode) => {
      if (typeof node.section_index !== "number") return;
      setActiveTocId(node.id);
      setLiveTocId(node.id);
      const { fragment } = splitHrefFragment(node.href);
      goToSection(node.section_index, {
        pageGoal: "start",
        anchor: fragment,
        recordReturn: true,
      });
    },
    [goToSection],
  );

  const handleSelectSearchMatch = useCallback(
    (match: BookSearchMatch) => {
      const q = searchInput.trim();
      if (!q) return;
      captureReturnPoint(session.sections[currentSection]?.title ?? tr("Bagian {0}", currentSection + 1));
      setActiveSearchQuery(q);
      pendingSearchRef.current = {
        query: q,
        occurrence: match.occurrence_in_section,
      };
      if (match.section_index === currentSection) {
        if (proseRef.current) {
          const range = applyAntiDriftSearchHighlight(
            proseRef.current,
            q,
            match.occurrence_in_section,
          );
          pendingSearchRef.current = null;
          if (range) revealDomTarget(range, true);
        }
      } else {
        setTabSection(bookId, match.section_index);
      }
    },
    [
      bookId,
      captureReturnPoint,
      currentSection,
      revealDomTarget,
      searchInput,
      session.sections,
      setTabSection,
    ],
  );

  const handleJumpToNote = useCallback(
    (note: Note) => {
      captureReturnPoint(
        session.sections[currentSection]?.title ??
          tr("Bagian {0}", currentSection + 1),
      );
      if (isPdf) {
        goToSection(note.chapter_index);
        return;
      }
      pendingHighlightNoteIdRef.current = note.id;
      if (note.chapter_index === currentSection) {
        const found = resolvedHighlightsRef.current.find(
          (e) => e.note.id === note.id,
        );
        if (found) {
          revealDomTarget(found.range, true);
          pendingHighlightNoteIdRef.current = null;
        }
      } else {
        setTabSection(bookId, note.chapter_index);
      }
    },
    [
      bookId,
      captureReturnPoint,
      currentSection,
      goToSection,
      isPdf,
      revealDomTarget,
      session.sections,
      setTabSection,
    ],
  );

  const handleJumpToBookmark = useCallback(
    (bm: Bookmark | ReadingProgress) => {
      captureReturnPoint(
        session.sections[currentSection]?.title ??
          tr("Bagian {0}", currentSection + 1),
      );
      pendingRestoreXPathRef.current = bm.xpath ?? null;
      const snippet = "snippet_text" in bm ? (bm.snippet_text ?? null) : null;
      if (bm.chapter_index !== currentSection && isPaginated) resumePageRef.current = bm.page;
      if (bm.chapter_index !== currentSection) excerptRef.current = snippet;
      if (bm.chapter_index === currentSection) {
        if (bm.xpath && proseRef.current) {
          const el = resolveXPath(bm.xpath, proseRef.current);
          const target = resumeRange(el, snippet) ?? el;
          if (isPaginated && scrollerRef.current) {
            scrollToPageIndex(resumePageIndex(bm.page, totalPages, target, scrollerRef.current, pageMetrics.stride, isRtl), true);
          } else if (target) revealDomTarget(target, true);
          pendingRestoreXPathRef.current = null;
        } else if (isPaginated) {
          scrollToPageIndex(Math.max(0, bm.page - 1), true);
        }
      } else {
        setTabSection(bookId, bm.chapter_index);
      }
    },
    [
      bookId,
      captureReturnPoint,
      currentSection,
      isPaginated,
      totalPages,
      pageMetrics.stride,
      isRtl,
      revealDomTarget,
      scrollToPageIndex,
      session.sections,
      setTabSection,
    ],
  );

  const handleReturnToPrevious = useCallback(() => {
    if (!returnBanner) return;
    const snap = returnBanner;
    setReturnBanner(null);
    if (snap.sectionIndex !== currentSection) {
      pendingRestoreXPathRef.current = snap.xpath ?? null;
      excerptRef.current = snap.snippet ?? null;
      resumePageRef.current = snap.page + 1;
      if (!isPaginated && snap.scrollTop) returnTop.current = snap.scrollTop;
      setTabSection(bookId, snap.sectionIndex);
    } else if (isPaginated) {
      scrollToPageIndex(snap.page, false);
    } else if (scrollerRef.current) {
      scrollerRef.current.scrollTop = snap.scrollTop;
    }
  }, [
    bookId,
    currentSection,
    isPaginated,
    returnBanner,
    scrollToPageIndex,
    setTabSection,
  ]);

  const handleOpenRsvp = useCallback(() => {
    if (!proseRef.current) return;
    const extracted = extractRsvpTokensFromProse(proseRef.current);
    setRsvpState(extracted);
  }, []);

  const handleCloseRsvp = useCallback(
    (finalBlockIndex: number | null) => {
      const blocks = rsvpState?.blocks ?? [];
      setRsvpState(null);
      if (
        finalBlockIndex !== null &&
        finalBlockIndex >= 0 &&
        finalBlockIndex < blocks.length
      ) {
        revealDomTarget(blocks[finalBlockIndex], true);
      }
    },
    [revealDomTarget, rsvpState?.blocks],
  );

  const handleSaveEditedNote = useCallback(
    async (updated: Note) => {
      const saved = await upsertNote(updated);
      setBookNotes((prev) => prev.some(n => n.id === saved.id) ? prev.map(n => n.id === saved.id ? saved : n) : [...prev, saved]);
      setStatusMessage(tr("Catatan disimpan."));
    },
    [setStatusMessage],
  );

  const handleDeleteEditedNote = useCallback(
    async (noteId: string) => {
      await deleteNote(noteId);
      setDeletedNote(editingNote);
      setBookNotes((prev) => prev.filter((n) => n.id !== noteId));
      setStatusMessage(tr("Catatan dihapus."));
    },
    [setStatusMessage, editingNote],
  );

  const handleUpsertTextRule = useCallback(async (rule: TextRule) => {
    const saved = await upsertTextRule(rule);
    setTextRules((prev) => {
      const exists = prev.some((r) => r.id === saved.id);
      return exists
        ? prev.map((r) => (r.id === saved.id ? saved : r))
        : [...prev, saved];
    });
  }, []);

  const handleDeleteTextRule = useCallback(async (ruleId: string) => {
    await deleteTextRule(ruleId);
    setTextRules((prev) => prev.filter((r) => r.id !== ruleId));
  }, []);

  const handleImportFont = useCallback(async () => {
    const added = await pickAndImportFont();
    if (added) {
      await refreshCustomFonts();
      handlePatchTypography({ font_family: `'${added.family_name}', serif` });
      setStatusMessage(
        tr('Font "{0}" diimpor dan diterapkan.', added.family_name),
      );
    }
  }, [handlePatchTypography, refreshCustomFonts, setStatusMessage]);

  const handlePdfCoverSaved = useCallback(() => {
    void refreshLibrary();
  }, [refreshLibrary]);

  const effectiveToc = useMemo(() => {
    if (isPdf && pdfOutline && pdfOutline.length > 0) {
      return pdfOutline;
    }
    return session.toc;
  }, [isPdf, pdfOutline, session.toc]);

  const filteredToc = useMemo(
    () => filterTocTree(effectiveToc, tocFilter),
    [effectiveToc, tocFilter],
  );

  const sectionTocCandidates = useMemo(
    () => collectSectionTocNodes(effectiveToc, currentSection),
    [effectiveToc, currentSection],
  );

  // Single-spine books map many chapters to one section through #fragment anchors.
  // Track which anchor the reader has actually reached so only one entry is active.
  useEffect(() => {
    if (!isReflowable || sectionTocCandidates.length < 2) {
      setLiveTocId(null);
      return;
    }
    const raf = requestAnimationFrame(() => {
      const prose = proseRef.current;
      const scroller = scrollerRef.current;
      if (!prose || !scroller) return;
      const sRect = scroller.getBoundingClientRect();
      let picked: string = sectionTocCandidates[0].id;
      for (let i = 1; i < sectionTocCandidates.length; i += 1) {
        const cand = sectionTocCandidates[i];
        const { fragment } = splitHrefFragment(cand.href);
        if (!fragment) continue;
        let el: Element | null = null;
        try {
          el = prose.querySelector(`#${CSS.escape(fragment)}`);
        } catch {
          el = null;
        }
        if (!el) continue;
        const rect = el.getBoundingClientRect();
        const passed = isPaginated
          ? rect.left < sRect.left + scroller.clientWidth - 2
          : rect.top <= sRect.top + 96;
        if (!passed) break;
        picked = cand.id;
      }
      setLiveTocId(picked);
    });
    return () => cancelAnimationFrame(raf);
  }, [
    currentPage,
    scrollRatio,
    currentSection,
    sectionPayload,
    sectionTocCandidates,
    isPaginated,
    isReflowable,
  ]);

  const activeTocNodeId = useMemo(() => {
    if (sectionTocCandidates.length === 0) return null;
    if (sectionTocCandidates.length === 1) return sectionTocCandidates[0].id;
    const ids = new Set(sectionTocCandidates.map((n) => n.id));
    if (liveTocId && ids.has(liveTocId)) return liveTocId;
    if (activeTocId && ids.has(activeTocId)) return activeTocId;
    return sectionTocCandidates[0].id;
  }, [sectionTocCandidates, liveTocId, activeTocId]);

  const scopedCssText = useMemo(() => {
    const sheets = sectionPayload?.scoped_css;
    if (!sheets || sheets.length === 0) return "";
    return sheets.join("\n");
  }, [sectionPayload?.scoped_css]);

  // High-priority user typography stylesheet injected AFTER publisher EPUB CSS
  // (and BEFORE per-book custom CSS) so every Layout control (line-height, font,
  // size, letter-spacing, paragraph gap, indent, alignment, bold/italic, theme fg)
  // works reliably even when an EPUB hardcodes cramped publisher rules on `p`/`div`.
  const userTypographyCss = useMemo(() => {
    const rawFamily = typography.sub_font_family
      ? `${typography.font_family}, ${typography.sub_font_family}`
      : typography.font_family;
    const safeFamily = rawFamily.replace(/[;{}]/g, "");
    const fs = Math.max(12, Math.min(36, typography.font_size_px || 19));
    const lh = Math.max(1.2, Math.min(2.6, typography.line_height || 1.8));
    const ls = Math.max(-1, Math.min(4, typography.letter_spacing_px || 0));
    const pGap = Math.max(
      0,
      Math.min(40, typography.paragraph_spacing_px ?? 16),
    );
    const align = typography.text_align === "justify" ? "justify" : "left";
    const fg = effectivePaperColors.fg;
    const s = ".hr-book-scope.hr-reader-prose";

    const rules: string[] = [
      ...(isPdfReflow
        ? [
            `${s} :is(h1,h2,h3) {text-align:start;text-wrap:balance;} ${s} > :is(h1,h2,h3):first-child {margin-top:0!important;} ${s} table {width:100%;table-layout:fixed;overflow-wrap:anywhere;}`,
          ]
        : []),
      `${s} { font-family: ${safeFamily} !important; font-size: ${fs}px !important; line-height: ${lh} !important; letter-spacing: ${ls}px !important; color: ${fg} !important; background-color: transparent !important; ${typography.direction === "verticalrl" ? "writing-mode: vertical-rl !important; text-orientation: mixed !important;" : "writing-mode: horizontal-tb !important;"} }`,
      `${s} p, ${s} div, ${s} li, ${s} dd, ${s} dt, ${s} blockquote, ${s} a, ${s} td, ${s} th, ${s} span:not(.hr-text-rule-delete):not(.hr-text-rule-replace):not(.hr-bionic-bold):not(.hr-text-color) { font-family: ${safeFamily} !important; line-height: ${lh} !important; letter-spacing: ${ls}px !important; }`,
      `${s} p, ${s} div, ${s} li, ${s} dd, ${s} dt, ${s} blockquote, ${s} a, ${s} td, ${s} th, ${s} span:not(.hr-text-rule-delete):not(.hr-text-rule-replace):not(sub):not(sup):not(small):not(rt) { font-size: ${fs}px !important; }`,
      `${s} p, ${s} div, ${s} section, ${s} article, ${s} li, ${s} dd, ${s} dt, ${s} blockquote, ${s} h1, ${s} h2, ${s} h3, ${s} h4, ${s} h5, ${s} h6, ${s} span:not(.hr-text-color) { color: ${fg} !important; }`,
      `${s} p, ${s} div, ${s} section, ${s} article, ${s} li, ${s} span:not(.hr-text-rule-highlight) { background-color: transparent !important; }`,
      `${s} h1, ${s} h2, ${s} h3, ${s} h4, ${s} h5, ${s} h6 { font-family: ${safeFamily} !important; letter-spacing: ${ls}px !important; margin-top: 1.35em !important; margin-bottom: 0.65em !important; }`,
      `${s} h1 { font-size: ${Math.round(fs * 1.48)}px !important; line-height: 1.32 !important; }`,
      `${s} h2 { font-size: ${Math.round(fs * 1.28)}px !important; line-height: 1.36 !important; }`,
      `${s} h3 { font-size: ${Math.round(fs * 1.14)}px !important; line-height: 1.4 !important; }`,
      `${s} h4, ${s} h5, ${s} h6 { font-size: ${Math.round(fs * 1.04)}px !important; line-height: 1.44 !important; }`,
      `${s} h1 *, ${s} h2 *, ${s} h3 *, ${s} h4 *, ${s} h5 *, ${s} h6 * { font-size: inherit !important; line-height: inherit !important; }`,
      `${s} p { margin-top: 0 !important; margin-bottom: ${pGap}px !important; }`,
      `${s} p:last-child { margin-bottom: 0 !important; }`,
      `${s} > p, ${s} > div > p, ${s} > section > p { margin-left: 0 !important; margin-right: 0 !important; padding-left: 0 !important; padding-right: 0 !important; }`,
      `${s} li { margin-bottom: ${Math.max(4, Math.round(pGap * 0.5))}px !important; }`,
      `${s} p:not([align="center"]):not([class*="center"]):not([class*="title"]):not([class*="judul"]):not([class*="bab"]):not([class*="chap"]):not([class*="head"]):not([class*="epigraph"]), ${s} li, ${s} dd, ${s} blockquote { text-align: ${align} !important; ${align === "justify" ? "text-justify: inter-word; hyphens: auto; -webkit-hyphens: auto;" : "hyphens: none; -webkit-hyphens: none;"} }`,
      typography.paragraph_indent
        ? `${s} p { text-indent: 1.75em !important; } ${s} h1 + p, ${s} h2 + p, ${s} h3 + p, ${s} h4 + p, ${s} hr + p, ${s} blockquote p, ${s} li p, ${s} figcaption, ${s} p[align="center"], ${s} p[class*="center"], ${s} p[class*="title"], ${s} p[class*="judul"], ${s} p[class*="bab"], ${s} p[class*="chap"], ${s} p[class*="head"] { text-indent: 0 !important; }`
        : `${s} p, ${s} div { text-indent: 0 !important; }`,
      `${s} code, ${s} pre, ${s} kbd, ${s} samp { font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace !important; font-size: ${Math.max(12, Math.round(fs * 0.88))}px !important; }`,
      `${s} code *, ${s} pre * { font-family: inherit !important; font-size: inherit !important; }`,
      `${s} sub, ${s} sup { font-size: 0.76em !important; line-height: 0 !important; }`,
      `${s} .hr-bionic-bold { font-weight: 700 !important; }`,
      `${s} .hr-text-rule-delete { font-size: 0 !important; line-height: 0 !important; letter-spacing: 0 !important; }`,
      `${s} .hr-text-rule-replace { font-size: 0 !important; letter-spacing: 0 !important; }`,
      `${s} .hr-text-rule-replace::after { font-size: ${fs}px !important; line-height: ${lh} !important; letter-spacing: ${ls}px !important; }`,
    ];

    if (typography.bold_text) {
      rules.push(
        `${s} p, ${s} div, ${s} li, ${s} dd, ${s} dt, ${s} blockquote, ${s} span:not(.hr-bionic-bold) { font-weight: 600 !important; }`,
      );
    }
    if (typography.italic_text) {
      rules.push(
        `${s} p, ${s} div, ${s} li, ${s} dd, ${s} dt, ${s} blockquote, ${s} span { font-style: italic !important; }`,
      );
    }

    return rules.join("\n");
  }, [
    isPdfReflow,
    effectivePaperColors.fg,
    typography.bold_text,
    typography.direction,
    typography.font_family,
    typography.font_size_px,
    typography.italic_text,
    typography.letter_spacing_px,
    typography.line_height,
    typography.paragraph_indent,
    typography.paragraph_spacing_px,
    typography.sub_font_family,
    typography.text_align,
  ]);

  const writingModeStyle: React.CSSProperties =
    typography.direction === "verticalrl"
      ? { writingMode: "vertical-rl", textOrientation: "mixed" }
      : { direction: typography.direction === "rtl" ? "rtl" : "ltr" };

  const proseInlineStyle: React.CSSProperties = {
    fontFamily: typography.sub_font_family
      ? `${typography.font_family}, ${typography.sub_font_family}`
      : typography.font_family,
    fontSize: `${typography.font_size_px}px`,
    lineHeight: typography.line_height,
    letterSpacing: `${typography.letter_spacing_px}px`,
    fontWeight: typography.bold_text ? 600 : 400,
    fontStyle: typography.italic_text ? "italic" : "normal",
    textAlign: typography.text_align === "justify" ? "justify" : "left",
    color: effectivePaperColors.fg,
    ["--hr-reader-fg" as string]: effectivePaperColors.fg,
    ["--hr-prose-font-size" as string]: `${typography.font_size_px}px`,
    ["--hr-paragraph-gap" as string]: `${typography.paragraph_spacing_px}px`,
    ["--hr-paragraph-indent" as string]: typography.paragraph_indent
      ? "1.8em"
      : "0",
    ...writingModeStyle,
  };
  proseStyleRef.current = proseInlineStyle;

  const canGoPrev = isPaginated
    ? currentPage > 0 || currentSection > 0
    : currentSection > 0;
  const canGoNext = isPaginated
    ? currentPage < totalPages - 1 || currentSection < totalUnits - 1
    : currentSection < totalUnits - 1;

  const visibleBookNotes = useMemo(
    () => bookNotes.filter((n) => n.content_format !== "ink_svg"),
    [bookNotes],
  );

  const filteredBookmarks = useMemo(() => {
    const q = bookmarkFilter.trim().toLowerCase();
    const list = q
      ? bookBookmarks.filter(
          (b) =>
            (b.label || "").toLowerCase().includes(q) ||
            (b.chapter_title || "").toLowerCase().includes(q),
        )
      : [...bookBookmarks];
    list.sort((a, b) => {
      if (bookmarkSort === "date_asc")
        return a.created_at.localeCompare(b.created_at);
      if (bookmarkSort === "progress_asc") return a.percentage - b.percentage;
      if (bookmarkSort === "progress_desc") return b.percentage - a.percentage;
      return b.created_at.localeCompare(a.created_at);
    });
    return list;
  }, [bookBookmarks, bookmarkFilter, bookmarkSort]);

  const filteredBookNotes = useMemo(() => {
    const q = noteFilter.trim().toLowerCase();
    const list = q
      ? visibleBookNotes.filter(
          (n) =>
            n.quote_text.toLowerCase().includes(q) ||
            n.note_content.toLowerCase().includes(q) ||
            n.chapter_title.toLowerCase().includes(q) ||
            n.tags.some((t) => t.toLowerCase().includes(q)),
        )
      : [...visibleBookNotes];
    list.sort((a, b) => {
      if (noteSort === "date_desc")
        return b.created_at.localeCompare(a.created_at);
      if (noteSort === "date_asc")
        return a.created_at.localeCompare(b.created_at);
      if (noteSort === "progress_desc") return b.percentage - a.percentage;
      return a.percentage - b.percentage;
    });
    return list;
  }, [visibleBookNotes, noteFilter, noteSort]);

  const bookCoverUrl = session.book.cover_hash
    ? buildYomiriUrl(protocolOrigin, `cover/${bookId}`)
    : null;

  const etaLabel = formatEtaMinutes(etaMinutes);

  const chromeShown =
    (!focus.hidden && (!isMobile || mobileChromeVisible)) ||
    tocOpen ||
    inspectorOpen ||
    Boolean(editingNote) ||
    readAloudOpen;

  return (
    <div className="hr-open-reader relative flex min-h-0 flex-1 flex-col overflow-hidden">
      {focus.overlay}
      {focus.active && !chromeShown && (
        <div className="flex min-h-10 shrink-0 items-center justify-end px-3">
          {focus.button}
        </div>
      )}
      {chromeShown && <div className="hr-progress-line pointer-events-none absolute inset-x-0 bottom-0 z-20 h-0.5"
        aria-hidden="true" style={{ transformOrigin: isRtl ? "right" : "left", background: "var(--hr-accent)", opacity: .42,
          transform: "scaleX(" + Math.min(1, Math.max(0, computedProgressPct / 100)) + ")" }} />}
      {returnBanner ? (
        <div className="hr-popover hr-fade-in absolute bottom-16 left-1/2 z-30 flex w-max max-w-[95%] -translate-x-1/2 flex-wrap items-center justify-center gap-1 rounded-2xl p-2 text-xs">
          <span className="max-w-52 truncate px-2">{isPaginated
            ? tr("{0} · hlm. {1}", returnBanner.label, returnBanner.page + 1)
            : !isReflowable ? tr("Halaman {0}", returnBanner.sectionIndex + 1) : returnBanner.label}</span>
          <button type="button" className="hr-pill-btn" onClick={handleReturnToPrevious}>
            <RotateCcw size={14} /> {tr("Kembali")}
          </button>
          <button type="button" className="hr-btn-primary-sm" onClick={() => setReturnBanner(null)}>
            {tr("Lanjutkan dari sini")}
          </button>
        </div>
      ) : resumeNotice && resumeReady && (
        <div role="status" className="hr-popover hr-fade-in pointer-events-none absolute bottom-16 left-1/2 z-20 w-max max-w-[94%] -translate-x-1/2 rounded-full px-4 py-2 text-xs">
          {tr("Terakhir dibaca {0}", new Date(resumeNotice.updated_at).toLocaleString(appLocale, { dateStyle: "medium", timeStyle: "short" }))}
        </div>
      )}
      {deletedNote && <UndoNote key={deletedNote.id} note={deletedNote} restore={handleSaveEditedNote} dismiss={() => setDeletedNote(null)} />}
      {/* Reader Action Bar (immersive auto-hide on phones) */}
      {chromeShown && (
        <div
          className={`flex shrink-0 items-center justify-between gap-2 border-b ${
            isMobile ? "min-h-12 px-2 pb-1" : "h-12 gap-3 px-4"
          }`}
          style={{
            backgroundColor: "var(--hr-bg)",
            borderColor: "var(--hr-border-subtle)",
          }}
        >
          <div className="flex min-w-0 items-center gap-1">
            <button
              type="button"
              onClick={() => setActiveTab("library")}
              className={isMobile ? "hr-icon-btn shrink-0" : "hr-btn-ghost"}
              style={
                isMobile
                  ? { width: 38, height: 38, color: "var(--hr-text)" }
                  : { color: "var(--hr-text)" }
              }
              title={tr("Kembali ke Pustaka")}
            >
              <ArrowLeft className={isMobile ? "h-5 w-5" : "h-4 w-4"} />
              {!isMobile && <span>{tr("Pustaka")}</span>}
            </button>

            <button
              type="button"
              onClick={() => {
                setTocOpen((v) => !v);
                if (isMobile) {
                  setInspectorOpen(false);
                  setEditingNote(null);
                }
              }}
              title={tr("Panel isi buku, pencarian, bookmark & catatan")}
              className="hr-icon-btn shrink-0"
              data-active={tocOpen}
              style={{ width: isMobile ? 36 : 32, height: isMobile ? 36 : 32 }}
            >
              <ListTree className="h-4 w-4" />
            </button>

            {!isMobile && (
              <button
                type="button"
                onClick={() => setKindleModalBook(session.book)}
                title={tr("Kirim buku ini ke Kindle")}
                className="hr-icon-btn"
                style={{ width: 32, height: 32 }}
              >
                <Send className="h-4 w-4" />
              </button>
            )}

            {!isMobile && (
              <button
                type="button"
                onClick={() => {
                  setTocOpen(true);
                  setLeftTab("search");
                  requestAnimationFrame(() => searchInputRef.current?.focus());
                }}
                title={tr("Cari teks dalam buku (Ctrl+F)")}
                className="hr-icon-btn"
                data-active={tocOpen && leftTab === "search"}
                style={{ width: 32, height: 32 }}
              >
                <Search className="h-4 w-4" />
              </button>
            )}

            <button
              type="button"
              onClick={() => void handleToggleBookmark()}
              title={tr("Tandai bookmark halaman ini")}
              className="hr-icon-btn shrink-0"
              data-active={Boolean(currentLocationBookmark)}
              style={{
                width: isMobile ? 36 : 32,
                height: isMobile ? 36 : 32,
                color: currentLocationBookmark ? "var(--hr-amber)" : undefined,
              }}
            >
              <BookmarkIcon className="h-4 w-4" />
            </button>

            {(isReflowable || isPdf) && (
              <button
                type="button"
                onClick={handleToggleReadAloud}
                title={tr("Baca suara (dengarkan buku)")}
                className="hr-icon-btn shrink-0"
                data-active={readAloudOpen}
                style={{
                  width: isMobile ? 36 : 32,
                  height: isMobile ? 36 : 32,
                }}
              >
                <Headphones className="h-4 w-4" />
              </button>
            )}

            <div className={isMobile ? "ml-1 min-w-0" : "ml-2 min-w-0"}>
              <div className="truncate text-[13px] font-semibold">
                {session.metadata.title}
              </div>
              {!isMobile && (
                <div
                  className="truncate text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {session.metadata.author || session.book.format.toUpperCase()}{" "}
                  •{" "}
                  {session.sections[currentSection]?.title ??
                    tr("Bagian {0}", currentSection + 1)}
                </div>
              )}
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1 sm:gap-2">
            {!isMobile && (
              <div className="flex items-center gap-0.5">
                <button
                  type="button"
                  disabled={!canGoPrev}
                  onClick={prevStep}
                  className="hr-icon-btn disabled:opacity-35"
                  style={{ width: 32, height: 32 }}
                  title={tr("Halaman / bab sebelumnya (←)")}
                >
                  <ChevronLeft className="h-4 w-4" />
                </button>
                <span
                  className="px-2 text-[12px] tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {isPaginated
                    ? tr(
                        "Hal {0}/{1} · Bab {2}/{3}",
                        currentPage + 1,
                        totalPages,
                        currentSection + 1,
                        totalUnits,
                      )
                    : `${currentSection + 1} / ${totalUnits}`}
                </span>
                <button
                  type="button"
                  disabled={!canGoNext}
                  onClick={nextStep}
                  className="hr-icon-btn disabled:opacity-35"
                  style={{ width: 32, height: 32 }}
                  title={tr("Halaman / bab berikutnya (→)")}
                >
                  <ChevronRight className="h-4 w-4" />
                </button>
              </div>
            )}

            {isReflowable && (
              <button
                type="button"
                onClick={() => {
                  setInspectorOpen((v) => !v);
                  setEditingNote(null);
                  if (isMobile) setTocOpen(false);
                }}
                title={tr("Tipografi, tema, bantu baca & aturan teks")}
                className="hr-pill-btn h-8 px-2.5 sm:px-3"
                data-active={inspectorOpen}
              >
                <SlidersHorizontal className="h-3.5 w-3.5" />
                <span>Aa</span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* Main Split Reader Stage */}
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {tocOpen && isMobile && (
          <div
            className="hr-fade-in fixed inset-0 z-40"
            style={{ backgroundColor: "rgba(0, 0, 0, 0.45)" }}
            onClick={() => setTocOpen(false)}
          />
        )}
        {tocOpen && (
          <aside
            className={
              isMobile
                ? "hr-drawer-left hr-safe-top hr-safe-bottom fixed inset-y-0 left-0 z-50 flex w-[min(86vw,310px)] flex-col border-r shadow-2xl"
                : "flex w-68 shrink-0 flex-col border-r"
            }
            style={{
              backgroundColor: "var(--hr-surface)",
              borderColor: "var(--hr-border-subtle)",
            }}
          >
            {/* 4-Tab Left Sidebar: Isi | Cari | Bookmark | Catatan */}
            <div className="px-3 pt-3 pb-2">
              <div className="hr-segment-full">
                {(
                  [
                    {
                      id: "toc",
                      label: tr("Isi"),
                      icon: <ListTree className="h-3 w-3" />,
                    },
                    {
                      id: "search",
                      label: tr("Cari"),
                      icon: <Search className="h-3 w-3" />,
                    },
                    {
                      id: "bookmarks",
                      label: `${bookBookmarks.length}`,
                      icon: <BookmarkIcon className="h-3 w-3" />,
                    },
                    {
                      id: "notes",
                      label: `${visibleBookNotes.length}`,
                      icon: <Highlighter className="h-3 w-3" />,
                    },
                  ] as {
                    id: LeftPanelTab;
                    label: string;
                    icon: React.ReactNode;
                  }[]
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setLeftTab(item.id);
                      if (item.id === "search") {
                        requestAnimationFrame(() =>
                          searchInputRef.current?.focus(),
                        );
                      }
                    }}
                    className="hr-segment-btn px-1 text-[11px]"
                    data-active={leftTab === item.id}
                  >
                    {item.icon}
                    <span>{item.label}</span>
                  </button>
                ))}
              </div>
            </div>

            {leftTab === "toc" ? (
              <>
                <div className="px-3 pb-2">
                  <input
                    value={tocFilter}
                    onChange={(e) => setTocFilter(e.target.value)}
                    placeholder={tr("Filter daftar isi…")}
                    className="h-8 w-full rounded-full px-3.5 text-xs outline-none placeholder:text-[var(--hr-text-faint)]"
                    style={{
                      backgroundColor: "var(--hr-bg)",
                      color: "var(--hr-text)",
                    }}
                  />
                </div>
                <div className="flex-1 overflow-y-auto px-2 pb-3">
                  {filteredToc.length === 0 ? (
                    <div
                      className="px-2 py-6 text-center text-xs"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {tr("Tidak ada bab yang cocok.")}
                    </div>
                  ) : (
                    <TocTree
                      nodes={filteredToc}
                      activeNodeId={activeTocNodeId}
                      onSelectNode={handleSelectTocNode}
                    />
                  )}
                </div>
              </>
            ) : leftTab === "search" ? (
              <>
                <div className="px-3 pb-2">
                  <div className="relative flex items-center">
                    <input
                      ref={searchInputRef}
                      value={searchInput}
                      onChange={(e) => setSearchInput(e.target.value)}
                      placeholder={tr("Cari frasa di seluruh buku…")}
                      className="h-8 w-full rounded-full pr-7 pl-3.5 text-xs outline-none placeholder:text-[var(--hr-text-faint)]"
                      style={{
                        backgroundColor: "var(--hr-bg)",
                        color: "var(--hr-text)",
                      }}
                    />
                    {searchInput && (
                      <button
                        type="button"
                        onClick={() => {
                          setSearchInput("");
                          setSearchResults([]);
                          setActiveSearchQuery("");
                          clearAntiDriftSearchHighlight();
                        }}
                        className="absolute right-2 rounded-full p-0.5 transition-colors hover:bg-[var(--hr-hover)]"
                        style={{ color: "var(--hr-text-muted)" }}
                        title={tr("Bersihkan Pencarian")}
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                  <div
                    className="mt-1.5 flex items-center justify-between px-1 text-[10px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    <span>
                      {searching
                        ? tr("Mencari…")
                        : searchInput.trim().length < 2
                          ? tr("Ketik min. 2 karakter")
                          : tr("{0} hasil ditemukan", searchResults.length)}
                    </span>
                    <span className="tabular-nums">Ctrl+F</span>
                  </div>
                </div>
                <div className="flex-1 overflow-y-auto px-2.5 pb-3">
                  {searchResults.length === 0 &&
                  !searching &&
                  searchInput.trim().length >= 2 ? (
                    <div
                      className="px-2 py-8 text-center text-xs"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {tr("Tidak ditemukan kecocokan.")}
                    </div>
                  ) : (
                    <div className="flex flex-col gap-1.5">
                      {searchResults.map((match, idx) => (
                        <button
                          key={`${match.section_index}-${match.occurrence_in_section}-${idx}`}
                          type="button"
                          onClick={() => handleSelectSearchMatch(match)}
                          className="rounded-xl p-2.5 text-left transition-colors hover:bg-[var(--hr-hover)]"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                          }}
                        >
                          <div
                            className="truncate text-[11px] font-medium"
                            style={{ color: "var(--hr-text)" }}
                          >
                            {match.section_title}
                          </div>
                          <div
                            className="mt-1 line-clamp-3 text-[11px] leading-snug"
                            style={{ color: "var(--hr-text-muted)" }}
                          >
                            {match.snippet}
                          </div>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </>
            ) : leftTab === "bookmarks" ? (
              <>
                <div className="space-y-1.5 px-3 pb-2">
                  <input
                    value={bookmarkFilter}
                    onChange={(e) => setBookmarkFilter(e.target.value)}
                    placeholder={tr("Filter bookmark…")}
                    className="h-8 w-full rounded-full px-3.5 text-xs outline-none placeholder:text-[var(--hr-text-faint)]"
                    style={{
                      backgroundColor: "var(--hr-bg)",
                      color: "var(--hr-text)",
                    }}
                  />
                  <select
                    value={bookmarkSort}
                    onChange={(e) =>
                      setBookmarkSort(e.target.value as typeof bookmarkSort)
                    }
                    className="hr-select h-7 w-full px-2.5 text-[11px]"
                    style={{
                      backgroundColor: "var(--hr-bg)",
                      color: "var(--hr-text-muted)",
                    }}
                  >
                    <option value="date_desc">{tr("Urut: Terbaru")}</option>
                    <option value="date_asc">{tr("Urut: Terlama")}</option>
                    <option value="progress_asc">
                      {tr("Urut: Posisi Awal → Akhir")}
                    </option>
                    <option value="progress_desc">
                      {tr("Urut: Posisi Akhir → Awal")}
                    </option>
                  </select>
                </div>
                <div className="flex-1 overflow-y-auto px-2.5 pb-3">
                  {session.progress?.cycle && !bookmarkFilter && (
                    <div className="px-3 py-2 text-xs tabular-nums text-[var(--hr-text-muted)]">
                      {tr("Posisi terjauh {0}%", session.progress.cycle.furthest_percentage.toFixed(1))}
                      {session.progress.cycle.finished_at && (
                        <div className="mt-1">
                          {session.progress.cycle.started_at
                            ? tr("Selesai pada {0}", new Date(session.progress.cycle.finished_at).toLocaleDateString(appLocale))
                            : tr("Selesai")}
                        </div>
                      )}
                    </div>
                  )}
                  {history.length > 0 && !bookmarkFilter && (
                    <details className="hr-card-inset mb-3 text-xs">
                      <summary className="cursor-pointer p-3 font-medium">{tr("Riwayat otomatis")} · {history.length}</summary>
                      {history.map((item, i) => (
                        <button key={i} type="button" className="block w-full rounded-xl p-3 text-left hover:bg-[var(--hr-hover)]"
                          onClick={() => { handleJumpToBookmark(item); if (isMobile) setTocOpen(false); }}>
                          <span className="block truncate">{item.chapter_title} · {item.percentage.toFixed(1)}%</span>
                          <span className="block truncate text-[var(--hr-text-muted)]">{item.snippet_text}</span>
                          <span className="text-[11px] text-[var(--hr-text-muted)]">{new Date(item.updated_at).toLocaleString(appLocale)}</span>
                        </button>
                      ))}
                    </details>
                  )}
                  {filteredBookmarks.length === 0 ? (
                    <div
                      className="px-2 py-8 text-center text-xs"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {bookBookmarks.length === 0
                        ? tr(
                            "Belum ada bookmark. Tekan Ctrl+D untuk menandai posisi saat ini.",
                          )
                        : tr("Tidak ada bookmark yang cocok.")}
                    </div>
                  ) : (
                    <div className="flex flex-col gap-1.5">
                      {filteredBookmarks.map((bm) => (
                        <div
                          key={bm.id}
                          className="group flex items-start justify-between gap-1.5 rounded-xl p-2.5 text-xs transition-colors hover:bg-[var(--hr-hover)]"
                          style={{ backgroundColor: "var(--hr-bg)" }}
                        >
                          <button
                            type="button"
                            onClick={() => handleJumpToBookmark(bm)}
                            className="min-w-0 flex-1 text-left"
                          >
                            <div className="line-clamp-2 text-[12px] font-medium">
                              {bm.label || bm.chapter_title}
                            </div>
                            <div
                              className="mt-1 text-[11px] tabular-nums"
                              style={{ color: "var(--hr-text-faint)" }}
                            >
                              {bm.chapter_title} • {bm.percentage.toFixed(1)}%
                            </div>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              void deleteBookmark(bm.id);
                              setBookBookmarks((prev) =>
                                prev.filter((x) => x.id !== bm.id),
                              );
                            }}
                            className="rounded-full p-1 opacity-0 transition-opacity group-hover:opacity-100 hover:bg-[var(--hr-surface)]"
                            style={{ color: "var(--hr-red)" }}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </>
            ) : (
              <>
                <div className="space-y-1.5 px-3 pb-2">
                  <input
                    value={noteFilter}
                    onChange={(e) => setNoteFilter(e.target.value)}
                    placeholder={tr("Filter catatan & sorotan…")}
                    className="h-8 w-full rounded-full px-3.5 text-xs outline-none placeholder:text-[var(--hr-text-faint)]"
                    style={{
                      backgroundColor: "var(--hr-bg)",
                      color: "var(--hr-text)",
                    }}
                  />
                  <select
                    value={noteSort}
                    onChange={(e) =>
                      setNoteSort(e.target.value as typeof noteSort)
                    }
                    className="hr-select h-7 w-full px-2.5 text-[11px]"
                    style={{
                      backgroundColor: "var(--hr-bg)",
                      color: "var(--hr-text-muted)",
                    }}
                  >
                    <option value="progress_asc">
                      {tr("Urut: Posisi Awal → Akhir")}
                    </option>
                    <option value="progress_desc">
                      {tr("Urut: Posisi Akhir → Awal")}
                    </option>
                    <option value="date_desc">{tr("Urut: Terbaru")}</option>
                    <option value="date_asc">{tr("Urut: Terlama")}</option>
                  </select>
                </div>
                <div className="flex-1 overflow-y-auto px-2.5 pb-3">
                  {filteredBookNotes.length === 0 ? (
                    <div
                      className="px-2 py-8 text-center text-xs"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {visibleBookNotes.length === 0
                        ? tr(
                            "Sorot teks pada halaman buku untuk membuat sorotan atau catatan.",
                          )
                        : tr("Tidak ada catatan yang cocok.")}
                    </div>
                  ) : (
                    <div className="flex flex-col gap-1.5">
                      {filteredBookNotes.map((note) => (
                        <div
                          key={note.id}
                          className="rounded-xl p-2.5 text-xs transition-colors"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                            borderLeft: `3px solid ${note.color_hex}`,
                          }}
                        >
                          <button
                            type="button"
                            onClick={() => handleJumpToNote(note)}
                            className="block w-full text-left"
                          >
                            <div className="line-clamp-3 text-[12px] leading-snug italic">
                              “{note.quote_text}”
                            </div>
                            {note.note_content && (
                              <div
                                className="mt-1.5 line-clamp-2 text-[11px]"
                                style={{ color: "var(--hr-text-muted)" }}
                              >
                                {note.note_content}
                              </div>
                            )}
                          </button>
                          <div
                            className="mt-2 flex items-center justify-between text-[11px]"
                            style={{ color: "var(--hr-text-faint)" }}
                          >
                            <span className="tabular-nums">
                              {note.percentage.toFixed(1)}%
                            </span>
                            <button
                              type="button"
                              onClick={() => {
                                setEditingNote(note);
                                setInspectorOpen(false);
                              }}
                              className="rounded-full px-2 py-0.5 font-medium hover:bg-[var(--hr-hover)]"
                              style={{ color: "var(--hr-text)" }}
                            >
                              Edit
                            </button>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </>
            )}
          </aside>
        )}

        {/* Format-Specific Viewport */}
        {isPdf && !isPdfReflow ? (
          <Suspense fallback={<p className="m-auto text-sm">{tr("Memuat…")}</p>}>
          <PdfCanvasViewer
            motion={pageTurnMode}
            rtl={isRtl}
            bookId={bookId}
            protocolOrigin={protocolOrigin}
            currentPage={currentSection}
            hasCover={Boolean(session.book.cover_hash)}
            notes={visibleBookNotes}
            onInkActive={setInkActive}
            onSwitchToReflow={() => setPdfViewMode("reflow")}
            onTotalPagesLoaded={setPdfPageCount}
            onOutlineLoaded={setPdfOutline}
            onChangePage={(page) => goToSection(page)}
            onCoverSaved={handlePdfCoverSaved}
            onTextSelected={handlePdfTextSelected}
            onClickHighlightNote={(note) => {
              setEditingNote(note);
              setInspectorOpen(false);
            }}
            onStatus={setStatusMessage}
          />
          </Suspense>
        ) : isComic ? (
          <ComicViewer
            motion={pageTurnMode}
            bookId={bookId}
            protocolOrigin={protocolOrigin}
            totalPages={totalUnits}
            currentPage={currentSection}
            onChangePage={(page) => goToSection(page)}
            onStatus={setStatusMessage}
          />
        ) : isFixedDoc ? (
          <FixedDocumentViewer
            motion={pageTurnMode}
            rtl={isRtl}
            bookId={bookId}
            format={format}
            protocolOrigin={protocolOrigin}
            totalPages={totalUnits}
            currentPage={currentSection}
            pageDimensions={session.page_dimensions}
            onChangePage={(page) => goToSection(page)}
            onStatus={setStatusMessage}
          />
        ) : (
          <div
            onWheel={isPaginated ? handlePaginatedWheel : undefined}
            className="relative flex min-h-0 flex-1 flex-col overflow-hidden"
            style={{
              backgroundColor: effectivePaperColors.bg,
              filter:
                typography.brightness && typography.brightness !== 1
                  ? `brightness(${typography.brightness})`
                  : undefined,
            }}
          >
            {/* Text Mode Secondary Bar */}
            {isPdfReflow && (
              <div
                className="hr-no-scrollbar flex h-11 shrink-0 items-center justify-between gap-1 overflow-x-auto border-b px-2 text-xs sm:px-4"
                style={{
                  backgroundColor: "var(--hr-surface)",
                  borderColor: "var(--hr-border-subtle)",
                }}
              >
                <div className="flex items-center gap-2.5">
                  <div
                    className="hr-segment"
                    title={tr(
                      "Pilih tampilan halaman asli atau teks yang mengalir",
                    )}
                  >
                    <button
                      type="button"
                      onClick={() => setPdfViewMode("fixed")}
                      className="hr-segment-btn"
                      data-active={false}
                    >
                      <FileText className="h-3.5 w-3.5" />
                      <span>{tr("Asli")}</span>
                    </button>
                    <button
                      type="button"
                      className="hr-segment-btn"
                      data-active={true}
                    >
                      <AlignLeft className="h-3.5 w-3.5" />
                      <span>{tr("Teks")}</span>
                    </button>
                  </div>
                  <span
                    className="hidden text-[12px] tabular-nums sm:inline"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Halaman")} {currentSection + 1} / {totalUnits}
                  </span>
                </div>
                <button
                  type="button"
                  className="hr-btn-ghost shrink-0 disabled:opacity-60"
                  disabled={
                    loadingSection ||
                    (pdfReflowMeta.usedOcr && !pdfReflowMeta.hasDigital)
                  }
                  onClick={() => {
                    setPdfSource({
                      key: sourceKey,
                      mode: pdfReflowMeta.usedOcr ? "digital" : "image",
                    });
                  }}
                  data-active={pdfReflowMeta.usedOcr}
                >
                  <ScanText className="h-3.5 w-3.5" />
                  {loadingSection && pdfReflowMeta.scanning
                    ? tr("Membaca…")
                    : pdfReflowMeta.usedOcr && pdfReflowMeta.hasDigital
                      ? tr("Teks PDF")
                      : pdfReflowMeta.hasScan
                        ? tr("Teks dari gambar")
                        : tr("Kenali teks")}
                </button>
              </div>
            )}
            <div
              ref={stageRef}
              className="relative flex min-h-0 flex-1 flex-col overflow-hidden"
            >
              {/* Scoped book stylesheet -> User Typography Override -> Per-Book Custom CSS */}
              {scopedCssText && (
                <style data-yomiri-book-css="true">{scopedCssText}</style>
              )}
              <style data-yomiri-user-typo="true">{userTypographyCss}</style>
              {bookStyleOverride?.custom_css && (
                <style data-yomiri-per-book-css="true">
                  {bookStyleOverride.custom_css}
                </style>
              )}

              {/* Corner Bookmark Ribbon Indicator */}
              {currentLocationBookmark && (
                <div
                  title={tr("Halaman ini memiliki Bookmark")}
                  className="hr-bookmark-ribbon pointer-events-none absolute top-0 right-5 z-20 flex h-7 w-5 items-end justify-center rounded-b pb-1 shadow-md"
                  style={{
                    backgroundColor: "var(--hr-amber)",
                    color: "var(--hr-accent-fg)",
                  }}
                >
                  <BookmarkIcon className="h-3 w-3" />
                </div>
              )}

              {/* Out-of-flow Note Icon Badges Overlay (zero DOM pollution inside book prose) */}
              {noteBadges.length > 0 && (
                <div className="pointer-events-none absolute inset-0 z-10 overflow-hidden">
                  {noteBadges.map((pin) => (
                    <button
                      key={pin.note.id}
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setEditingNote(pin.note);
                        setInspectorOpen(false);
                      }}
                      title={pin.note.note_content}
                      className="pointer-events-auto absolute flex h-5 w-5 items-center justify-center rounded-full border shadow-sm transition-transform hover:scale-110"
                      style={{
                        left: `${pin.left}px`,
                        top: `${pin.top}px`,
                        backgroundColor: "var(--hr-elevated)",
                        borderColor: pin.note.color_hex,
                        color: "var(--hr-text)",
                      }}
                    >
                      <MessageSquare className="h-2.5 w-2.5" />
                    </button>
                  ))}
                </div>
              )}

              {/* Host-Layer Reading Ruler Overlay */}
              <ReadingRulerOverlay
                active={typography.reading_ruler}
                mode={typography.reading_ruler_mode}
                opacity={typography.reading_ruler_opacity}
                writingDirection={typography.direction}
                stageRef={stageRef}
                proseRef={proseRef}
                layoutKey={`${currentSection}-${currentPage}-${scrollRatio.toFixed(2)}-${stageSize.width}x${stageSize.height}-${typography.direction}`}
              />

              {/* Paragraph Focus Mode — Zen Card Portal */}
              {typography.paragraph_focus &&
                typography.paragraph_focus_zen_card &&
                zenParagraphs.length > 0 && (
                  <div
                    className="absolute inset-0 z-30 flex items-center justify-center p-6 backdrop-blur-xs"
                    style={{ backgroundColor: "rgba(0, 0, 0, 0.58)" }}
                    onClick={(e) => e.stopPropagation()}
                  >
                    <div
                      className="flex max-h-[82%] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border"
                      style={{
                        backgroundColor: effectivePaperColors.bg,
                        borderColor: "var(--hr-border)",
                        color: effectivePaperColors.fg,
                        boxShadow: "var(--hr-shadow)",
                      }}
                    >
                      <div
                        className="flex items-center justify-between border-b px-5 py-3 text-xs"
                        style={{
                          borderColor: "var(--hr-border-subtle)",
                          backgroundColor: "var(--hr-surface)",
                          color: "var(--hr-text-muted)",
                        }}
                      >
                        <span className="font-medium tabular-nums">
                          {tr("Fokus Zen · Paragraf")}{" "}
                          {Math.min(
                            zenParagraphIndex + 1,
                            zenParagraphs.length,
                          )}{" "}
                          / {zenParagraphs.length}
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            handlePatchTypography({
                              paragraph_focus_zen_card: false,
                            })
                          }
                          className="hr-btn-ghost"
                          style={{ color: "var(--hr-text)" }}
                        >
                          <X className="h-3.5 w-3.5" />
                          <span>{tr("Tutup")}</span>
                        </button>
                      </div>
                      <div
                        className="flex-1 overflow-y-auto px-9 py-8"
                        style={{
                          fontFamily: proseInlineStyle.fontFamily,
                          fontSize: `${Math.min(typography.font_size_px + 2, 34)}px`,
                          lineHeight: Math.max(typography.line_height, 1.65),
                          letterSpacing: proseInlineStyle.letterSpacing,
                          textAlign: proseInlineStyle.textAlign,
                        }}
                      >
                        {
                          zenParagraphs[
                            Math.min(
                              zenParagraphIndex,
                              zenParagraphs.length - 1,
                            )
                          ]
                        }
                      </div>
                      <div
                        className="flex items-center justify-between border-t px-5 py-3 text-xs"
                        style={{
                          borderColor: "var(--hr-border-subtle)",
                          backgroundColor: "var(--hr-surface)",
                          color: "var(--hr-text-muted)",
                        }}
                      >
                        <button
                          type="button"
                          disabled={zenParagraphIndex <= 0}
                          onClick={() => stepZenParagraph(-1)}
                          className="hr-pill-btn disabled:opacity-35"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                            color: "var(--hr-text)",
                          }}
                        >
                          <ChevronLeft className="h-3.5 w-3.5" />
                          <span>{tr("Sebelumnya")}</span>
                        </button>
                        <span className="truncate px-3 text-[11px]">
                          {session.sections[currentSection]?.title ??
                            tr("Bagian {0}", currentSection + 1)}
                        </span>
                        <button
                          type="button"
                          disabled={
                            zenParagraphIndex >= zenParagraphs.length - 1
                          }
                          onClick={() => stepZenParagraph(1)}
                          className="hr-pill-btn disabled:opacity-35"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                            color: "var(--hr-text)",
                          }}
                        >
                          <span>{tr("Berikutnya")}</span>
                          <ChevronRight className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                )}

              {isPdfReflow &&
                !loadingSection &&
                !sectionError &&
                sectionPayload?.html === "" && (
                  <div
                    role="status"
                    className="pointer-events-none absolute inset-0 flex items-center justify-center px-8 text-center text-sm"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr(
                      "Tidak ada teks yang terbaca. Pilih Asli untuk melihat halaman ini.",
                    )}
                  </div>
                )}
              {loadingSection ? (
                <div
                  className="flex h-full items-center justify-center text-xs"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {isPdfReflow
                    ? pdfReflowMeta.scanning
                      ? tr("Membaca…")
                      : tr("Memuat…")
                    : tr("Memuat bab…")}
                </div>
              ) : sectionError ? (
                <div className="mx-auto max-w-xl p-8 text-xs">
                  <div
                    className="hr-card rounded-2xl p-5"
                    style={{ color: "var(--hr-red)" }}
                  >
                    {sectionError}
                  </div>
                </div>
              ) : isPaginated ? (
                /* True Horizontal Multi-Column Paginated Stage (Single / Double) — Clean Full-Bleed Paper */
                <div
                  ref={paginatedHostRef}
                  className="relative flex flex-1 items-center justify-center overflow-hidden"
                  style={{
                    ["--hr-sheet" as string]: effectivePaperColors.bg,
                    paddingTop: `${pageMetrics.padY}px`,
                    paddingBottom: `${pageMetrics.padY}px`,
                  }}
                  onClick={handleProseClick}
                  onMouseUp={handleProseMouseUp}
                  {...pageSwipe}
                >
                  <div
                    ref={scrollerRef}
                    className="hr-paginated-viewport overflow-hidden"
                    style={{
                      width: `${pageMetrics.viewportWidth}px`,
                      height: `${pageMetrics.viewportHeight}px`,
                      direction: isRtl ? "rtl" : "ltr",
                    }}
                  >
                    <div
                      style={{
                        width: `${pageMetrics.viewportWidth}px`,
                        height: `${pageMetrics.viewportHeight}px`,
                        columnWidth: `${pageMetrics.colWidth}px`,
                        columnGap: `${pageMetrics.colGap}px`,
                        columnFill: "auto",
                      }}
                    >
                      <article
                        id="yomiri-prose-root"
                        ref={proseRef}
                        className={`hr-book-scope hr-reader-prose ${typography.paragraph_focus ? "hr-focus-mode" : ""}`}
                        style={proseInlineStyle}
                        dangerouslySetInnerHTML={{
                          __html: sectionPayload?.html ?? "",
                        }}
                      />
                      {isDouble && needsTailSpacer && (
                        <div
                          aria-hidden="true"
                          style={{
                            breakBefore: "column",
                            height: "1px",
                            width: "1px",
                          }}
                        />
                      )}
                    </div>
                  </div>

                  {/* Full-bleed Tactile Paper Curl / 3D Spine Flip Overlay (ONLY active during page turn) */}
                  {paperTurn && (
                    <PaperTurnOverlay
                      key={paperTurn.id}
                      snapshot={paperTurn}
                      dragProgressRef={dragProgressRef}
                    />
                  )}
                </div>
              ) : (
                /* Continuous Vertical Scroll (or Vertical-RL) Stage */
                <div
                  ref={scrollerRef}
                  onScroll={handleScrollContainerScroll}
                  onClick={handleProseClick}
                  onMouseUp={handleProseMouseUp}
                  className="flex-1 overflow-y-auto"
                >
                  <article
                    id="yomiri-prose-root"
                    ref={proseRef}
                    className={`hr-book-scope hr-reader-prose mx-auto ${typography.paragraph_focus ? "hr-focus-mode" : ""}`}
                    style={{
                      maxWidth: "860px",
                      paddingLeft: isMobile
                        ? "22px"
                        : `${typography.margin_horizontal_px}px`,
                      paddingRight: isMobile
                        ? "22px"
                        : `${typography.margin_horizontal_px}px`,
                      paddingTop: `${typography.margin_vertical_px}px`,
                      paddingBottom: "84px",
                      ...proseInlineStyle,
                    }}
                    dangerouslySetInnerHTML={{
                      __html: sectionPayload?.html ?? "",
                    }}
                  />

                  <div
                    className="mx-auto mb-10 flex max-w-2xl items-center justify-between border-t px-6 pt-5 text-xs"
                    style={{ borderColor: "var(--hr-border-subtle)" }}
                  >
                    <button
                      type="button"
                      disabled={currentSection <= 0}
                      onClick={() =>
                        goToSection(currentSection - 1, { pageGoal: "start" })
                      }
                      className="hr-pill-btn disabled:opacity-35"
                      style={{ color: "var(--hr-text)" }}
                    >
                      <ChevronLeft className="h-3.5 w-3.5" />
                      <span>
                        {isPdfReflow
                          ? tr("Halaman sebelumnya")
                          : tr("Bab Sebelumnya")}
                      </span>
                    </button>
                    <button
                      type="button"
                      disabled={currentSection >= totalUnits - 1}
                      onClick={() =>
                        goToSection(currentSection + 1, { pageGoal: "start" })
                      }
                      className="hr-pill-btn disabled:opacity-35"
                      style={{ color: "var(--hr-text)" }}
                    >
                      <span>
                        {isPdfReflow
                          ? tr("Halaman berikutnya")
                          : tr("Bab Berikutnya")}
                      </span>
                      <ChevronRight className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {/* Right Sidebars: Typography Inspector OR Note Editor Drawer */}
        {editingNote ? (
          isMobile ? (
            <div
              className="hr-fade-in fixed inset-0 z-50 flex flex-col justify-end"
              style={{ backgroundColor: "rgba(0, 0, 0, 0.45)" }}
              onClick={() => setEditingNote(null)}
            >
              <div onClick={(e) => e.stopPropagation()}>
                <NoteEditorDrawer key={editingNote.id}
                  note={editingNote}
                  availableTags={globalNoteTags}
                  onSave={handleSaveEditedNote}
                  onDelete={handleDeleteEditedNote}
                  onAddGlobalTag={addGlobalNoteTag}
                  onOpenQuoteCard={(n) =>
                    setQuoteCard({
                      quote: n.quote_text,
                      noteContent: n.note_content,
                      bookTitle: session.metadata.title,
                      bookAuthor: session.metadata.author,
                      chapterTitle: n.chapter_title,
                      percentage: n.percentage,
                      coverUrl: bookCoverUrl,
                    })
                  }
                  onClose={() => setEditingNote(null)}
                  mobileSheet
                />
              </div>
            </div>
          ) : (
            <NoteEditorDrawer key={editingNote.id}
              note={editingNote}
              availableTags={globalNoteTags}
              onSave={handleSaveEditedNote}
              onDelete={handleDeleteEditedNote}
              onAddGlobalTag={addGlobalNoteTag}
              onOpenQuoteCard={(n) =>
                setQuoteCard({
                  quote: n.quote_text,
                  noteContent: n.note_content,
                  bookTitle: session.metadata.title,
                  bookAuthor: session.metadata.author,
                  chapterTitle: n.chapter_title,
                  percentage: n.percentage,
                  coverUrl: bookCoverUrl,
                })
              }
              onClose={() => setEditingNote(null)}
            />
          )
        ) : (
          isReflowable &&
          inspectorOpen &&
          (isMobile ? (
            <div
              className="hr-fade-in fixed inset-0 z-50 flex flex-col justify-end"
              style={{ backgroundColor: "rgba(0, 0, 0, 0.45)" }}
              onClick={() => setInspectorOpen(false)}
            >
              <div onClick={(e) => e.stopPropagation()}>
                <TypographyInspector
                  bookId={bookId}
                  theme={theme}
                  typography={typography}
                  bookOverride={bookStyleOverride}
                  customFonts={customFonts}
                  textRules={textRules}
                  autoScrollActive={autoScrollActive}
                  onChangeTheme={setTheme}
                  onPatchTypography={handlePatchTypography}
                  onTogglePerBookOverride={handleTogglePerBookOverride}
                  onUpdateBookCustomCss={handleUpdateBookCustomCss}
                  onResetBookOverride={handleResetBookOverride}
                  onImportCustomFont={handleImportFont}
                  onUpsertTextRule={handleUpsertTextRule}
                  onDeleteTextRule={handleDeleteTextRule}
                  onToggleAutoScroll={() => setAutoScrollActive((v) => !v)}
                  onOpenRsvp={handleOpenRsvp}
                  mobileSheet
                  onClose={() => setInspectorOpen(false)}
                />
              </div>
            </div>
          ) : (
            <TypographyInspector
              bookId={bookId}
              theme={theme}
              typography={typography}
              bookOverride={bookStyleOverride}
              customFonts={customFonts}
              textRules={textRules}
              autoScrollActive={autoScrollActive}
              onChangeTheme={setTheme}
              onPatchTypography={handlePatchTypography}
              onTogglePerBookOverride={handleTogglePerBookOverride}
              onUpdateBookCustomCss={handleUpdateBookCustomCss}
              onResetBookOverride={handleResetBookOverride}
              onImportCustomFont={handleImportFont}
              onUpsertTextRule={handleUpsertTextRule}
              onDeleteTextRule={handleDeleteTextRule}
              onToggleAutoScroll={() => setAutoScrollActive((v) => !v)}
              onOpenRsvp={handleOpenRsvp}
            />
          ))
        )}
      </div>

      {/* Slim Chapter / Page Progress Scrubber + Live Session Timer & EWMA ETA */}
      {chromeShown && (
        <div
          className={`flex shrink-0 items-center gap-3 border-t text-[12px] ${
            isMobile ? "min-h-11 px-4 pt-1" : "h-10 px-5"
          }`}
          style={{
            backgroundColor: "var(--hr-bg)",
            borderColor: "var(--hr-border-subtle)",
            color: "var(--hr-text-muted)",
          }}
        >
          {focus.button}
          <span className="shrink-0 font-medium tabular-nums">
            {computedProgressPct.toFixed(1)}%
          </span>
          <input
            type="range"
            min={0}
            max={
              isPaginated && totalUnits === 1
                ? Math.max(totalPages - 1, 0)
                : Math.max(totalUnits - 1, 0)
            }
            value={
              isPaginated && totalUnits === 1 ? currentPage : currentSection
            }
            onChange={(e) => {
              const val = Number(e.target.value);
              if (isPaginated && totalUnits === 1) {
                scrollToPageIndex(val, false);
              } else {
                goToSection(val, { pageGoal: "start" });
              }
            }}
            className="min-w-0 flex-1"
          />
          {etaLabel && (
            <span
              className="hidden shrink-0 text-[11px] md:inline"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {etaLabel}
            </span>
          )}
          <span
            className="hidden shrink-0 text-[11px] tabular-nums sm:inline"
            style={{ color: "var(--hr-text-faint)" }}
            title={tr("Durasi sesi baca aktif")}
          >
            {tr("Sesi")} {formatDurationCompact(sessionSeconds)}
          </span>
          <span className="shrink-0 tabular-nums">
            {isPaginated
              ? isMobile
                ? isPdfReflow && totalUnits > 1
                  ? `${currentSection + 1}/${totalUnits}${totalPages > 1 ? " · " + (currentPage + 1) + "/" + totalPages : ""}`
                  : `${currentPage + 1}/${totalPages}`
                : tr(
                    "Hal {0}/{1} · {2}/{3}",
                    currentPage + 1,
                    totalPages,
                    currentSection + 1,
                    totalUnits,
                  )
              : `${currentSection + 1}/${totalUnits}`}
          </span>
        </div>
      )}

      {/* Floating Selection Popover */}
      {selectionState && (
        <SelectionPopover
          anchor={selectionState.anchor}
          onHighlight={(style, colorHex) =>
            void persistSelectionAsNote(selectionState, style, colorHex, false)
          }
          onAddNote={(style, colorHex) =>
            void persistSelectionAsNote(selectionState, style, colorHex, true)
          }
          onCopy={(text) => {
            void navigator.clipboard.writeText(text);
            window.getSelection()?.removeAllRanges();
            setSelectionState(null);
            setStatusMessage(tr("Teks disalin ke clipboard."));
          }}
          onQuoteCard={(text) => {
            setSelectionState(null);
            setQuoteCard({
              quote: text,
              bookTitle: session.metadata.title,
              bookAuthor: session.metadata.author,
              chapterTitle:
                session.sections[currentSection]?.title ??
                tr("Bagian {0}", currentSection + 1),
              percentage: computedProgressPct,
              coverUrl: bookCoverUrl,
            });
          }}
          onLookupDictionary={(text) => {
            const rect = selectionState.anchor.rect;
            const sentence = selectionState.textAnchor?.text_quote
              ? `${selectionState.textAnchor.text_quote.prefix}${selectionState.textAnchor.text_quote.exact}${selectionState.textAnchor.text_quote.suffix}`.trim()
              : undefined;
            setSelectionState(null);
            setDictLookup({ word: text, sentence, rect });
          }}
          onReadFromHere={
            isReflowable || isPdf
              ? (text) => {
                  setSelectionState(null);
                  void buildAndStartReadAloud(text);
                }
              : undefined
          }
          onSearchInBook={
            isReflowable
              ? (text) => {
                  setSelectionState(null);
                  setTocOpen(true);
                  setLeftTab("search");
                  setSearchInput(text.slice(0, 64));
                }
              : undefined
          }
          onSearchWeb={(text) => {
            setSelectionState(null);
            openWebSearch(text);
          }}
          onDismiss={() => setSelectionState(null)}
        />
      )}

      {/* Overlapping Highlights Disambiguation Popover */}
      {overlapPicker && (
        <div
          className="fixed inset-0 z-40"
          onClick={() => setOverlapPicker(null)}
        >
          <div
            className="hr-popover fixed w-76 overflow-hidden"
            style={{
              left: `${Math.min(
                Math.max(12, overlapPicker.x),
                Math.max(12, window.innerWidth - 316),
              )}px`,
              top: `${Math.min(
                Math.max(12, overlapPicker.y + 8),
                Math.max(12, window.innerHeight - 250),
              )}px`,
              color: "var(--hr-text)",
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div
              className="flex items-center justify-between border-b px-3.5 py-2.5 text-xs font-medium"
              style={{
                borderColor: "var(--hr-border-subtle)",
                color: "var(--hr-text-muted)",
              }}
            >
              <span>
                {tr("Pilih Sorotan ({0})", overlapPicker.notes.length)}
              </span>
              <button
                type="button"
                onClick={() => setOverlapPicker(null)}
                className="hr-icon-btn"
                style={{ width: 24, height: 24 }}
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
            <div className="max-h-56 space-y-0.5 overflow-y-auto p-1.5">
              {overlapPicker.notes.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  onClick={() => {
                    setOverlapPicker(null);
                    setEditingNote(n);
                    setInspectorOpen(false);
                  }}
                  className="flex w-full items-start gap-2.5 rounded-xl px-2.5 py-2 text-left text-xs transition-colors hover:bg-[var(--hr-hover)]"
                >
                  <span
                    className="mt-1 h-2.5 w-2.5 shrink-0 rounded-full"
                    style={{
                      backgroundColor: n.color_hex,
                      boxShadow: "inset 0 0 0 1px rgba(128,128,128,0.3)",
                    }}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="line-clamp-2 text-[12px] italic">
                      “{n.quote_text}”
                    </div>
                    {n.note_content && (
                      <div
                        className="mt-0.5 line-clamp-1 text-[11px]"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        {n.note_content}
                      </div>
                    )}
                  </div>
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* Inline Footnote Popover */}
      {footnote && (
        <FootnotePopover
          footnote={footnote}
          onJumpToSource={() => {
            const targetSec = footnote.targetSectionIndex;
            const targetFrag = footnote.targetFragment;
            setFootnote(null);
            goToSection(targetSec, {
              pageGoal: "start",
              anchor: targetFrag,
              recordReturn: true,
            });
          }}
          onClose={() => setFootnote(null)}
        />
      )}

      {/* Host-Layer RSVP Speed Reading Modal */}
      {rsvpState && (
        <RsvpOverlay
          tokens={rsvpState.tokens}
          onPlayingChange={setRsvpPlaying}
          initialWpm={typography.rsvp_wpm}
          onChangeWpm={(wpm) => handlePatchTypography({ rsvp_wpm: wpm })}
          onClose={handleCloseRsvp}
        />
      )}

      {/* Quote Card Studio Modal */}
      {quoteCard && (
        <QuoteCardModal
          data={quoteCard}
          onClose={() => setQuoteCard(null)}
          onStatus={(msg) => setStatusMessage(msg)}
        />
      )}

      {/* Offline Local Dictionary Popover */}
      {dictLookup && (
        <DictionaryPopover
          bookId={bookId}
          chapterTitle={
            session.sections[currentSection]?.title ??
            tr("Bagian {0}", currentSection + 1)
          }
          initialWord={dictLookup.word}
          contextSentence={dictLookup.sentence}
          rect={dictLookup.rect}
          onClose={() => setDictLookup(null)}
          onOpenSettings={() => {
            setActiveTab("library");
            setActiveNav("settings");
          }}
          onStatus={(msg) => setStatusMessage(msg)}
        />
      )}

      {/* Floating Quiet Ivory Read Aloud Player Bar */}
      {readAloudOpen && (
        <ReadAloudBar
          playing={readAloudPlaying}
          currentIndex={readAloudIndex}
          totalSegments={readAloudTotal}
          activeText={readAloudActiveText}
          rate={readAloudRate}
          voices={readAloudVoices}
          selectedVoiceUri={readAloudVoiceUri}
          sleepMode={sleepMode}
          sleepRemainingSec={sleepRemainingSec}
          onTogglePlay={handleToggleReadAloud}
          onPrev={() => {
            if (readAloudIndex > 0) speakSegmentAt(readAloudIndex - 1);
          }}
          onNext={() => {
            if (readAloudIndex + 1 < readAloudTotal) {
              speakSegmentAt(readAloudIndex + 1);
            }
          }}
          onStop={stopReadAloud}
          onChangeRate={(r) => {
            setReadAloudRate(r);
            readAloudRateRef.current = r;
            if (readAloudPlaying) speakSegmentAt(readAloudIndex);
          }}
          onChangeVoice={(uri) => {
            setReadAloudVoiceUri(uri);
            readAloudVoiceRef.current = uri;
            if (readAloudPlaying) speakSegmentAt(readAloudIndex);
          }}
          onRefreshVoices={refreshReadAloudVoices}
          onChangeSleepMode={setSleepMode}
          onStatus={setStatusMessage}
        />
      )}
    </div>
  );
}
