import {ReadingProfiles,ReadingControls} from "./ReadingProfiles";
import { tr, type Message } from "../../lib/i18n";
import { useMemo, useState } from "react";
import {
  AlignJustify,
  AlignLeft,
  ChevronDown,
  ChevronRight,
  Columns2,
  FileText,
  Minus,
  Plus,
  RotateCcw,
  ScrollText,
  Sparkles,
  Sun,
  Trash2,
  Upload,
  Volume2,
  Zap,
} from "lucide-react";
import { paperSound } from "../../lib/paperAudio";
import { findPaperPreset, PAPER_PRESET_THEMES } from "../../lib/readingAids";
import type {
  AppTheme,
  BookStyleOverride,
  CustomFont,
  ReaderTypography,
  ReaderViewMode,
  TextColorWordGroup,
  TextRule,
  WritingDirection,
} from "../../lib/tauri";

interface TypographyInspectorProps {
  format:string;
  applyBook:(style:Partial<ReaderTypography>)=>Promise<boolean>;
  bookId: string;
  theme: AppTheme;
  typography: ReaderTypography;
  bookOverride: BookStyleOverride | null;
  customFonts: CustomFont[];
  textRules: TextRule[];
  autoScrollActive: boolean;
  onChangeTheme: (theme: AppTheme) => void;
  onPatchTypography: (patch: Partial<ReaderTypography>) => void;
  onTogglePerBookOverride: (enabled: boolean) => void;
  onUpdateBookCustomCss: (css: string) => void;
  onResetBookOverride: () => void;
  onImportCustomFont: () => Promise<void>;
  onUpsertTextRule: (rule: TextRule) => Promise<void>;
  onDeleteTextRule: (ruleId: string) => Promise<void>;
  onToggleAutoScroll: () => void;
  onOpenRsvp: () => void;
  mobileSheet?: boolean;
  onClose?: () => void;
}

type InspectorTab = "appearance" | "page" | "aids";

const BUILTIN_FONTS = [
  { label: "Literata Serif", value: "Literata, Georgia, Cambria, serif" },
  { label: "Inter Sans", value: "Inter, 'Segoe UI', system-ui, sans-serif" },
  { label: "Georgia", value: "Georgia, 'Times New Roman', serif" },
  { label: "JetBrains Mono", value: "'JetBrains Mono', Consolas, monospace" },
];

const APP_THEMES: { id: AppTheme; label: string; bg: string; fg: string }[] = [
  { id: "obsidian_dark", label: "Obsidian", bg: "#18181a", fg: "#ececef" },
  { id: "paper_light", label: "Paper", bg: "#f6f6f4", fg: "#1c1c1e" },
  { id: "warm_sepia", label: "Sepia", bg: "#f3ede2", fg: "#2c241d" },
];

/** 6 most-loved paper presets shown up front; remaining presets expand on demand. */
const QUICK_PRESET_IDS = [
  "paper_soft",
  "parchment",
  "sage_eye",
  "eink_warm",
  "charcoal",
  "midnight_ink",
];

interface ComfortPreset {
  id: "compact" | "comfortable" | "airy";
  label: Message;
  hint: Message;
  patch: Partial<ReaderTypography>;
}

const COMFORT_PRESETS: ComfortPreset[] = [
  {
    id: "compact",
    label: "Ringkas",
    hint: "Lebih padat",
    patch: {
      line_height: 1.55,
      paragraph_spacing_px: 10,
      margin_horizontal_px: 44,
      margin_vertical_px: 28,
      letter_spacing_px: 0,
    },
  },
  {
    id: "comfortable",
    label: "Nyaman",
    hint: "Standar buku",
    patch: {
      line_height: 1.8,
      paragraph_spacing_px: 16,
      margin_horizontal_px: 72,
      margin_vertical_px: 44,
      letter_spacing_px: 0,
    },
  },
  {
    id: "airy",
    label: "Lega",
    hint: "Ekstra lapang",
    patch: {
      line_height: 2.05,
      paragraph_spacing_px: 22,
      margin_horizontal_px: 104,
      margin_vertical_px: 56,
      letter_spacing_px: 0.2,
    },
  },
];

const WORD_GROUP_PALETTE = [
  "#e06c75",
  "#d19a66",
  "#e5c07b",
  "#98c379",
  "#56b6c2",
  "#61afef",
  "#c678dd",
  "#f472b6",
  "#fb923c",
  "#a3e635",
];

const RULE_HIGHLIGHT_SWATCHES = [
  "#FEF3CD",
  "#D4EDDA",
  "#D6EAF8",
  "#FADBD8",
  "#E8DAEF",
  "#FDEBD0",
];

function ToggleSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className="hr-switch"
    >
      <span className="hr-switch-thumb" />
    </button>
  );
}

export function TypographyInspector({
  format,applyBook,
  bookId,
  theme,
  typography,
  bookOverride,
  customFonts,
  textRules,
  autoScrollActive,
  onChangeTheme,
  onPatchTypography,
  onTogglePerBookOverride,
  onUpdateBookCustomCss,
  onResetBookOverride,
  onImportCustomFont,
  onUpsertTextRule,
  onDeleteTextRule,
  onToggleAutoScroll,
  onOpenRsvp,
  mobileSheet = false,
  onClose,
}: TypographyInspectorProps) {
  const [tab, setTab] = useState<InspectorTab>("appearance");
  const [showAllPresets, setShowAllPresets] = useState(() =>
    Boolean(
      typography.preset_theme &&
        !QUICK_PRESET_IDS.includes(typography.preset_theme),
    ),
  );
  const [showFineLayout, setShowFineLayout] = useState(false);

  const [ruleName, setRuleName] = useState("");
  const [rulePattern, setRulePattern] = useState("");
  const [ruleReplacement, setRuleReplacement] = useState("");
  const [ruleAction, setRuleAction] = useState<
    "replace" | "delete" | "highlight"
  >("replace");
  const [ruleRegex, setRuleRegex] = useState(false);
  const [ruleCaseSensitive, setRuleCaseSensitive] = useState(false);
  const [ruleHighlightColor, setRuleHighlightColor] = useState("#FEF3CD");
  const [ruleBookOnly, setRuleBookOnly] = useState(true);

  const [wgLabel, setWgLabel] = useState("");
  const [wgWords, setWgWords] = useState("");
  const [wgColor, setWgColor] = useState(WORD_GROUP_PALETTE[0]);
  const [wgWholeWord, setWgWholeWord] = useState(true);

  const perBookEnabled = Boolean(bookOverride?.enabled);

  const allFonts = [
    ...BUILTIN_FONTS,
    ...customFonts.map((f) => ({
      label: tr("{0} (Lokal)", f.family_name),
      value: `'${f.family_name}', serif`,
    })),
  ];

  const quickPresets = useMemo(
    () =>
      QUICK_PRESET_IDS.map((id) =>
        PAPER_PRESET_THEMES.find((p) => p.id === id),
      ).filter((p): p is (typeof PAPER_PRESET_THEMES)[number] => Boolean(p)),
    [],
  );

  // Resolve current visual paper bg/fg so color pickers match the active theme
  const activeColorPreview = useMemo(() => {
    if (typography.custom_bg_hex || typography.custom_fg_hex) {
      return {
        bg: typography.custom_bg_hex || "#f6f6f4",
        fg: typography.custom_fg_hex || "#1c1c1e",
      };
    }
    const preset = findPaperPreset(typography.preset_theme);
    if (preset) return { bg: preset.bg, fg: preset.fg };
    const base = APP_THEMES.find((t) => t.id === theme) ?? APP_THEMES[1];
    return { bg: base.bg, fg: base.fg };
  }, [
    theme,
    typography.custom_bg_hex,
    typography.custom_fg_hex,
    typography.preset_theme,
  ]);

  const activeComfortId = useMemo(() => {
    for (const p of COMFORT_PRESETS) {
      const lhMatch =
        Math.abs(
          (typography.line_height ?? 1.8) - (p.patch.line_height ?? 1.8),
        ) < 0.04;
      const gapMatch =
        Math.abs(
          (typography.paragraph_spacing_px ?? 16) -
            (p.patch.paragraph_spacing_px ?? 16),
        ) <= 2;
      const mxMatch =
        Math.abs(
          (typography.margin_horizontal_px ?? 72) -
            (p.patch.margin_horizontal_px ?? 72),
        ) <= 6;
      if (lhMatch && gapMatch && mxMatch) return p.id;
    }
    return null;
  }, [
    typography.line_height,
    typography.margin_horizontal_px,
    typography.paragraph_spacing_px,
  ]);

  const handleAddWordGroup = () => {
    const parsedWords = wgWords
      .split(/[,;\n]+/)
      .map((w) => w.trim())
      .filter((w) => w.length > 0);
    if (parsedWords.length === 0) return;

    const nextGroup: TextColorWordGroup = {
      id: `wg-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      label: wgLabel.trim() || parsedWords[0].slice(0, 20),
      words: parsedWords,
      color_hex: wgColor,
      whole_word: wgWholeWord,
      enabled: true,
    };
    const existing = typography.text_color.word_groups ?? [];
    onPatchTypography({
      text_color: {
        ...typography.text_color,
        word_groups: [...existing, nextGroup],
      },
    });
    setWgLabel("");
    setWgWords("");
  };

  const handleToggleWordGroup = (groupId: string, enabled: boolean) => {
    const existing = typography.text_color.word_groups ?? [];
    onPatchTypography({
      text_color: {
        ...typography.text_color,
        word_groups: existing.map((g) =>
          g.id === groupId ? { ...g, enabled } : g,
        ),
      },
    });
  };

  const handleDeleteWordGroup = (groupId: string) => {
    const existing = typography.text_color.word_groups ?? [];
    onPatchTypography({
      text_color: {
        ...typography.text_color,
        word_groups: existing.filter((g) => g.id !== groupId),
      },
    });
  };

  const handleAddRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!rulePattern.trim()) return;
    const now = new Date().toISOString();
    await onUpsertTextRule({
      id: "",
      book_id: ruleBookOnly ? bookId : null,
      name: ruleName.trim() || rulePattern.trim().slice(0, 24),
      pattern: rulePattern,
      replacement: ruleReplacement,
      action: ruleAction,
      is_regex: ruleRegex,
      case_sensitive: ruleCaseSensitive,
      highlight_color: ruleAction === "highlight" ? ruleHighlightColor : null,
      enabled: true,
      sort_order: textRules.length,
      created_at: now,
      updated_at: now,
      deleted_at: null,
    });
    setRuleName("");
    setRulePattern("");
    setRuleReplacement("");
  };

  const isScrollMode = typography.view_mode === "scroll";

  return (
    <aside
      className={
        mobileSheet
          ? "hr-sheet-up hr-safe-bottom flex max-h-[80vh] w-full flex-col overflow-hidden rounded-t-2xl border-t text-xs"
          : "flex w-[328px] shrink-0 flex-col border-l text-xs"
      }
      style={{
        backgroundColor: mobileSheet
          ? "var(--hr-elevated)"
          : "var(--hr-surface)",
        borderColor: mobileSheet
          ? "var(--hr-border)"
          : "var(--hr-border-subtle)",
        boxShadow: mobileSheet ? "var(--hr-shadow)" : undefined,
      }}
    >
      {mobileSheet && (
        <div className="flex shrink-0 flex-col items-center pt-2">
          <div
            className="h-1 w-10 rounded-full"
            style={{ backgroundColor: "var(--hr-border)" }}
          />
          <div className="flex w-full items-center justify-between px-4 pt-1.5 pb-0.5">
            <span className="text-[13px] font-semibold">
              {tr("Tampilan & Baca")}
            </span>
            {onClose && (
              <button
                type="button"
                onClick={onClose}
                className="hr-btn-ghost h-8 px-2.5 text-[12px]"
              >
                {tr("Selesai")}
              </button>
            )}
          </div>
        </div>
      )}

      {/* Per-Book Scope Toggle Header */}
      <div
        className="flex h-11 shrink-0 items-center justify-between border-b px-4"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <div className="flex items-center gap-2.5">
          <ToggleSwitch
            checked={perBookEnabled}
            onChange={onTogglePerBookOverride}
            label={tr("Gaya khusus buku ini")}
          />
          <span className="text-xs font-medium">{tr("Khusus buku ini")}</span>
        </div>
        {perBookEnabled && (
          <button
            type="button"
            onClick={onResetBookOverride}
            title={tr("Kembalikan ke pengaturan global")}
            className="hr-btn-ghost h-7 px-2 text-[11px]"
          >
            <RotateCcw className="h-3 w-3" />
            <span>Reset</span>
          </button>
        )}
      </div>

      {/* 3 Crisp Single-Word Tabs — Never wraps */}
      <div className="shrink-0 px-4 pt-3 pb-1">
        <div className="hr-segment-full">
          {(
            [
              { id: "appearance", label: tr("Tampilan") },
              { id: "page", label: tr("Halaman") },
              { id: "aids", label: tr("Bantu") },
            ] as { id: InspectorTab; label: string }[]
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className="hr-segment-btn text-[12px]"
              data-active={tab === t.id}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex flex-1 flex-col gap-4 overflow-y-auto p-4">
        {/* ======================== TAB 1: TAMPILAN ======================== */}
        {tab === "appearance" && (
          <>
            <ReadingProfiles value={typography} format={format} applyBook={applyBook}/>
            <ReadingControls value={typography} patch={onPatchTypography} gestures={false}/>
            {/* Quick Font Size Stepper — #1 Most Frequent Reader Action */}
            <div className="hr-card-inset space-y-2.5 rounded-2xl p-3">
              <div className="flex items-center justify-between gap-2">
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({
                      font_size_px: Math.max(12, typography.font_size_px - 1),
                    })
                  }
                  disabled={typography.font_size_px <= 12}
                  title={tr("Perkecil huruf")}
                  className="flex h-9 flex-1 items-center justify-center gap-1 rounded-xl text-sm font-medium transition-colors hover:bg-[var(--hr-hover)] disabled:opacity-35"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  <Minus className="h-3.5 w-3.5" />
                  <span className="text-xs">A</span>
                </button>
                <div className="min-w-[54px] text-center">
                  <div className="text-[13px] font-semibold tabular-nums">
                    {Math.round(typography.font_size_px)} px
                  </div>
                  <div
                    className="text-[10px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {tr("Ukuran")}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({
                      font_size_px: Math.min(36, typography.font_size_px + 1),
                    })
                  }
                  disabled={typography.font_size_px >= 36}
                  title={tr("Perbesar huruf")}
                  className="flex h-9 flex-1 items-center justify-center gap-1 rounded-xl text-sm font-medium transition-colors hover:bg-[var(--hr-hover)] disabled:opacity-35"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  <span className="text-[15px]">A</span>
                  <Plus className="h-3.5 w-3.5" />
                </button>
              </div>
              <input
                type="range"
                min={12}
                max={36}
                step={1}
                value={typography.font_size_px}
                onChange={(e) =>
                  onPatchTypography({ font_size_px: Number(e.target.value) })
                }
                className="w-full"
              />
            </div>

            {/* Primary Themes + Curated Quick Paper Swatches */}
            <div className="space-y-2.5">
              <div className="flex items-center justify-between">
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Warna kertas")}
                </span>
                {(typography.preset_theme ||
                  typography.custom_bg_hex ||
                  typography.custom_fg_hex) && (
                  <button
                    type="button"
                    onClick={() =>
                      onPatchTypography({
                        preset_theme: "",
                        custom_bg_hex: "",
                        custom_fg_hex: "",
                      })
                    }
                    className="text-[11px] hover:underline"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Reset
                  </button>
                )}
              </div>

              <div className="grid grid-cols-3 gap-2">
                {APP_THEMES.map((t) => {
                  const active =
                    theme === t.id &&
                    !typography.preset_theme &&
                    !typography.custom_bg_hex;
                  return (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => {
                        onChangeTheme(t.id);
                        onPatchTypography({
                          preset_theme: "",
                          custom_bg_hex: "",
                          custom_fg_hex: "",
                        });
                      }}
                      className="rounded-xl py-2.5 text-xs font-medium transition-all"
                      style={{
                        backgroundColor: t.bg,
                        color: t.fg,
                        boxShadow: active
                          ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                          : "inset 0 0 0 1px rgba(128,128,128,0.22)",
                      }}
                    >
                      {t.label}
                    </button>
                  );
                })}
              </div>

              {/* 6 Curated Paper Swatches */}
              <div className="flex items-center justify-between gap-1.5 pt-0.5">
                {quickPresets.map((preset) => {
                  const active = typography.preset_theme === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      title={preset.name}
                      onClick={() =>
                        onPatchTypography({
                          preset_theme: preset.id,
                          custom_bg_hex: "",
                          custom_fg_hex: "",
                        })
                      }
                      className="flex h-8 flex-1 items-center justify-center rounded-full text-[11px] font-semibold transition-all"
                      style={{
                        backgroundColor: preset.bg,
                        color: preset.fg,
                        boxShadow: active
                          ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                          : "inset 0 0 0 1px rgba(128,128,128,0.25)",
                      }}
                    >
                      Aa
                    </button>
                  );
                })}
              </div>

              {/* Progressive disclosure for all 20 paper tones + custom hex */}
              <button
                type="button"
                onClick={() => setShowAllPresets((v) => !v)}
                className="flex w-full items-center justify-between rounded-xl px-2.5 py-1.5 text-[11px] transition-colors hover:bg-[var(--hr-hover)]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>
                  {showAllPresets
                    ? tr("Sembunyikan pilihan warna lain")
                    : tr("Lihat semua 20 warna kertas & warna kustom")}
                </span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${showAllPresets ? "rotate-180" : ""}`}
                />
              </button>

              {showAllPresets && (
                <div className="hr-card-inset space-y-3 rounded-2xl p-3">
                  <div className="grid grid-cols-4 gap-1.5">
                    {PAPER_PRESET_THEMES.map((preset) => {
                      const active = typography.preset_theme === preset.id;
                      return (
                        <button
                          key={preset.id}
                          type="button"
                          title={preset.name}
                          onClick={() =>
                            onPatchTypography({
                              preset_theme: preset.id,
                              custom_bg_hex: "",
                              custom_fg_hex: "",
                            })
                          }
                          className="flex items-center justify-center rounded-xl py-1.5 text-[11px] font-semibold transition-all"
                          style={{
                            backgroundColor: preset.bg,
                            color: preset.fg,
                            boxShadow: active
                              ? "0 0 0 2px var(--hr-bg), 0 0 0 3.5px var(--hr-text)"
                              : "inset 0 0 0 1px rgba(128,128,128,0.22)",
                          }}
                        >
                          Aa
                        </button>
                      );
                    })}
                  </div>

                  <div className="grid grid-cols-2 gap-2">
                    <label
                      className="flex cursor-pointer items-center justify-between rounded-xl px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    >
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Latar")}
                      </span>
                      <input
                        type="color"
                        value={activeColorPreview.bg}
                        onChange={(e) =>
                          onPatchTypography({
                            custom_bg_hex: e.target.value,
                            preset_theme: "",
                          })
                        }
                        className="h-5 w-6 cursor-pointer border-0 bg-transparent p-0"
                      />
                    </label>
                    <label
                      className="flex cursor-pointer items-center justify-between rounded-xl px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    >
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Teks")}
                      </span>
                      <input
                        type="color"
                        value={activeColorPreview.fg}
                        onChange={(e) =>
                          onPatchTypography({
                            custom_fg_hex: e.target.value,
                            preset_theme: "",
                          })
                        }
                        className="h-5 w-6 cursor-pointer border-0 bg-transparent p-0"
                      />
                    </label>
                  </div>
                </div>
              )}
            </div>

            {/* Brightness */}
            <div className="hr-card-inset flex items-center gap-2.5 rounded-2xl px-3 py-2.5">
              <Sun
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <input
                type="range"
                min={0.35}
                max={1.1}
                step={0.05}
                value={typography.brightness ?? 1}
                onChange={(e) =>
                  onPatchTypography({ brightness: Number(e.target.value) })
                }
                aria-label={tr("Kecerahan halaman")}
                className="flex-1"
              />
              <span
                className="w-9 text-right text-[11px] font-medium tabular-nums"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {Math.round((typography.brightness ?? 1) * 100)}%
              </span>
            </div>

            {/* Font Family & Quick Text Style Pills */}
            <div className="space-y-2.5">
              <div className="flex items-center justify-between">
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Jenis huruf")}
                </span>
                <button
                  type="button"
                  onClick={() => void onImportCustomFont()}
                  className="hr-btn-ghost h-6 px-2 text-[11px]"
                >
                  <Upload className="h-3 w-3" />
                  <span>{tr("Impor")}</span>
                </button>
              </div>
              <select
                value={
                  allFonts.some((f) => f.value === typography.font_family)
                    ? typography.font_family
                    : BUILTIN_FONTS[0].value
                }
                onChange={(e) =>
                  onPatchTypography({ font_family: e.target.value })
                }
                className="hr-select h-9 w-full px-3 text-xs"
                style={{ backgroundColor: "var(--hr-bg)" }}
              >
                {allFonts.map((f) => (
                  <option key={f.label} value={f.value}>
                    {f.label}
                  </option>
                ))}
              </select>

              <div className="grid grid-cols-3 gap-1.5">
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({ bold_text: !typography.bold_text })
                  }
                  className="hr-pill-btn h-8 text-xs"
                  data-active={typography.bold_text}
                  style={{
                    backgroundColor: typography.bold_text
                      ? "var(--hr-selected)"
                      : "var(--hr-bg)",
                  }}
                >
                  <span className="font-bold">B</span>
                  <span>{tr("Tebal")}</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({ italic_text: !typography.italic_text })
                  }
                  className="hr-pill-btn h-8 text-xs"
                  data-active={typography.italic_text}
                  style={{
                    backgroundColor: typography.italic_text
                      ? "var(--hr-selected)"
                      : "var(--hr-bg)",
                  }}
                >
                  <span className="font-serif text-[13px] italic">I</span>
                  <span>{tr("Miring")}</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({
                      paragraph_indent: !typography.paragraph_indent,
                    })
                  }
                  className="hr-pill-btn h-8 text-xs"
                  data-active={typography.paragraph_indent}
                  style={{
                    backgroundColor: typography.paragraph_indent
                      ? "var(--hr-selected)"
                      : "var(--hr-bg)",
                  }}
                >
                  <span>{tr("Indentasi")}</span>
                </button>
              </div>
            </div>
          </>
        )}

        {/* ======================== TAB 2: HALAMAN ======================== */}
        {tab === "page" && (
          <>
            <ReadingControls value={typography} patch={onPatchTypography} gestures/>
            {/* 1-Click Reading Comfort Presets (Replaces slider fatigue!) */}
            <div>
              <div
                className="mb-2 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Kenyamanan baca")}
              </div>
              <div className="grid grid-cols-3 gap-2">
                {COMFORT_PRESETS.map((preset) => {
                  const active = activeComfortId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => onPatchTypography(preset.patch)}
                      className="flex flex-col items-center rounded-2xl px-2 py-2.5 text-center transition-all"
                      style={{
                        backgroundColor: active
                          ? "var(--hr-selected)"
                          : "var(--hr-bg)",
                        boxShadow: active
                          ? "inset 0 0 0 1.5px var(--hr-text)"
                          : "inset 0 0 0 1px var(--hr-border-subtle)",
                      }}
                    >
                      <span className="text-xs font-semibold">
                        {tr(preset.label)}
                      </span>
                      <span
                        className="mt-0.5 text-[10px]"
                        style={{ color: "var(--hr-text-faint)" }}
                      >
                        {tr(preset.hint)}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Layout Mode, Alignment, Page Turn & Sound grouped cleanly */}
            <div className="hr-card-inset space-y-3.5 rounded-2xl p-3.5">
              <div>
                <div
                  className="mb-1.5 text-[11px] font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Mode halaman")}
                </div>
                <div
                  className="hr-segment-full"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  {(
                    [
                      {
                        id: "single",
                        label: tr("Tunggal"),
                        icon: <FileText className="h-3.5 w-3.5" />,
                      },
                      {
                        id: "double",
                        label: tr("Dua"),
                        icon: <Columns2 className="h-3.5 w-3.5" />,
                      },
                      {
                        id: "scroll",
                        label: tr("Gulir"),
                        icon: <ScrollText className="h-3.5 w-3.5" />,
                      },
                    ] as {
                      id: ReaderViewMode;
                      label: string;
                      icon: React.ReactNode;
                    }[]
                  ).map((mode) => (
                    <button
                      key={mode.id}
                      type="button"
                      onClick={() => onPatchTypography({ view_mode: mode.id, reader_options: { autoSpread: false } })}
                      className="hr-segment-btn text-[11px]"
                      data-active={typography.view_mode === mode.id}
                    >
                      {mode.icon}
                      <span>{mode.label}</span>
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <div
                  className="mb-1.5 text-[11px] font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Perataan teks")}
                </div>
                <div
                  className="hr-segment-full"
                  style={{ backgroundColor: "var(--hr-surface)" }}
                >
                  <button
                    type="button"
                    onClick={() => onPatchTypography({ text_align: "left" })}
                    className="hr-segment-btn text-[11px]"
                    data-active={typography.text_align === "left"}
                  >
                    <AlignLeft className="h-3.5 w-3.5" />
                    <span>{tr("Rata kiri")}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => onPatchTypography({ text_align: "justify" })}
                    className="hr-segment-btn text-[11px]"
                    data-active={typography.text_align === "justify"}
                  >
                    <AlignJustify className="h-3.5 w-3.5" />
                    <span>{tr("Rata kanan-kiri")}</span>
                  </button>
                </div>
              </div>

              {!isScrollMode && (
                <>
                  <div
                    className="border-t pt-3"
                    style={{ borderColor: "var(--hr-border-subtle)" }}
                  >
                    <div
                      className="mb-1.5 text-[11px] font-medium"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {tr("Animasi balik halaman")}
                    </div>
                    <div
                      className="hr-segment-full flex-wrap"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    >
                      {(
                        [
                          { id: "curl", label: tr("Gulung") },
                          { id: "slide", label: tr("Geser") },
                          { id: "fade", label: tr("Pudar") },
                          { id: "push", label: tr("Dorong") },
                          { id: "none", label: tr("Mati") },
                        ] as const
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() =>
                            onPatchTypography({ page_turn_mode: opt.id })
                          }
                          className="hr-segment-btn text-[11px]"
                          data-active={
                            (typography.page_turn_mode ?? "curl") === opt.id
                          }
                        >
                          <span>{opt.label}</span>
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2">
                        <Volume2
                          className="h-3.5 w-3.5"
                          style={{ color: "var(--hr-text-muted)" }}
                        />
                        <span className="text-xs font-medium">
                          {tr("Suara membalik kertas")}
                        </span>
                      </div>
                      <ToggleSwitch
                        checked={typography.page_turn_sound ?? true}
                        onChange={(next) => {
                          onPatchTypography({ page_turn_sound: next });
                          if (next) {
                            paperSound.playTurn({
                              direction: "forward",
                              volume: typography.page_turn_sound_volume ?? 0.55,
                            });
                          }
                        }}
                        label={tr("Suara membalik kertas")}
                      />
                    </div>

                    {(typography.page_turn_sound ?? true) && (
                      <div className="flex items-center gap-2.5 pt-0.5">
                        <span
                          className="text-[11px]"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          Volume
                        </span>
                        <input
                          type="range"
                          min={0.1}
                          max={1}
                          step={0.05}
                          value={typography.page_turn_sound_volume ?? 0.55}
                          onChange={(e) =>
                            onPatchTypography({
                              page_turn_sound_volume: Number(e.target.value),
                            })
                          }
                          onPointerUp={(e) =>
                            paperSound.playTurn({
                              direction: "forward",
                              volume: Number(
                                (e.target as HTMLInputElement).value,
                              ),
                            })
                          }
                          className="flex-1"
                        />
                        <span
                          className="w-8 text-right text-[11px] tabular-nums"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          {Math.round(
                            (typography.page_turn_sound_volume ?? 0.55) * 100,
                          )}
                          %
                        </span>
                      </div>
                    )}
                  </div>
                </>
              )}
            </div>

            {/* Fine-tuning Sliders — Collapsible so page stays calm & uncluttered */}
            <div className="hr-card-inset rounded-2xl">
              <button
                type="button"
                onClick={() => setShowFineLayout((v) => !v)}
                className="flex w-full items-center justify-between px-3.5 py-2.5 text-left"
              >
                <div>
                  <div className="text-xs font-medium">
                    {tr("Sesuaikan detail jarak & margin")}
                  </div>
                  <div
                    className="text-[10px] tabular-nums"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {tr("Baris")} {typography.line_height.toFixed(2)}{" "}
                    {tr("· Paragraf")}{" "}
                    {Math.round(typography.paragraph_spacing_px)}px · Margin{" "}
                    {Math.round(typography.margin_horizontal_px)}px
                  </div>
                </div>
                <ChevronDown
                  className={`h-4 w-4 shrink-0 transition-transform ${showFineLayout ? "rotate-180" : ""}`}
                  style={{ color: "var(--hr-text-muted)" }}
                />
              </button>

              {showFineLayout && (
                <div
                  className="space-y-3 border-t px-3.5 pt-3 pb-3.5"
                  style={{ borderColor: "var(--hr-border-subtle)" }}
                >
                  <div>
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Spasi baris")}
                      </span>
                      <span className="tabular-nums">
                        {typography.line_height.toFixed(2)}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={1.2}
                      max={2.4}
                      step={0.05}
                      value={typography.line_height}
                      onChange={(e) =>
                        onPatchTypography({
                          line_height: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </div>

                  <div>
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Jarak paragraf")}
                      </span>
                      <span className="tabular-nums">
                        {Math.round(typography.paragraph_spacing_px)} px
                      </span>
                    </div>
                    <input
                      type="range"
                      min={4}
                      max={36}
                      step={2}
                      value={typography.paragraph_spacing_px}
                      onChange={(e) =>
                        onPatchTypography({
                          paragraph_spacing_px: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </div>

                  <div>
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Margin samping")}
                      </span>
                      <span className="tabular-nums">
                        {Math.round(typography.margin_horizontal_px)} px
                      </span>
                    </div>
                    <input
                      type="range"
                      min={16}
                      max={180}
                      step={4}
                      value={typography.margin_horizontal_px}
                      onChange={(e) =>
                        onPatchTypography({
                          margin_horizontal_px: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </div>

                  <div>
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Margin atas & bawah")}
                      </span>
                      <span className="tabular-nums">
                        {Math.round(typography.margin_vertical_px)} px
                      </span>
                    </div>
                    <input
                      type="range"
                      min={16}
                      max={100}
                      step={4}
                      value={typography.margin_vertical_px}
                      onChange={(e) =>
                        onPatchTypography({
                          margin_vertical_px: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </div>

                  <div>
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Spasi huruf")}
                      </span>
                      <span className="tabular-nums">
                        {typography.letter_spacing_px.toFixed(1)} px
                      </span>
                    </div>
                    <input
                      type="range"
                      min={-1}
                      max={4}
                      step={0.2}
                      value={typography.letter_spacing_px}
                      onChange={(e) =>
                        onPatchTypography({
                          letter_spacing_px: Number(e.target.value),
                        })
                      }
                      className="w-full"
                    />
                  </div>

                  {typography.view_mode === "double" && (
                    <div>
                      <div className="mb-1 flex justify-between text-[11px]">
                        <span style={{ color: "var(--hr-text-muted)" }}>
                          {tr("Jarak antar dua halaman")}
                        </span>
                        <span className="tabular-nums">
                          {Math.round(typography.page_gap_px)} px
                        </span>
                      </div>
                      <input
                        type="range"
                        min={24}
                        max={96}
                        step={4}
                        value={typography.page_gap_px}
                        onChange={(e) =>
                          onPatchTypography({
                            page_gap_px: Number(e.target.value),
                          })
                        }
                        className="w-full"
                      />
                    </div>
                  )}

                  <div
                    className="space-y-2.5 border-t pt-3"
                    style={{ borderColor: "var(--hr-border-subtle)" }}
                  >
                    <div>
                      <div
                        className="mb-1 text-[11px] font-medium"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        {tr("Arah baca")}
                      </div>
                      <div
                        className="hr-segment-full"
                        style={{ backgroundColor: "var(--hr-surface)" }}
                      >
                        {(
                          [
                            { id: "ltr", label: tr("Kiri → Kanan") },
                            { id: "rtl", label: tr("Kanan → Kiri") },
                            { id: "verticalrl", label: tr("Vertikal") },
                          ] as { id: WritingDirection; label: string }[]
                        ).map((dir) => (
                          <button
                            key={dir.id}
                            type="button"
                            onClick={() =>
                              onPatchTypography({ direction: dir.id })
                            }
                            className="hr-segment-btn text-[10.5px]"
                            data-active={typography.direction === dir.id}
                          >
                            {dir.label}
                          </button>
                        ))}
                      </div>
                    </div>

                    <div>
                      <div
                        className="mb-1 text-[11px] font-medium"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        {tr("Huruf cadangan")}
                      </div>
                      <select
                        value={typography.sub_font_family ?? ""}
                        onChange={(e) =>
                          onPatchTypography({
                            sub_font_family: e.target.value,
                          })
                        }
                        className="hr-select h-8 w-full px-2.5 text-xs"
                        style={{ backgroundColor: "var(--hr-surface)" }}
                      >
                        <option value="">{tr("Otomatis (Sistem)")}</option>
                        {allFonts.map((f) => (
                          <option key={`sub-${f.label}`} value={f.value}>
                            {f.label}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() =>
                onPatchTypography({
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
                  direction: "ltr",
                  paragraph_indent: false,
                  bold_text: false,
                  italic_text: false,
                })
              }
              className="hr-btn-ghost w-full justify-center text-[11px]"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>{tr("Kembalikan standar baca nyaman")}</span>
            </button>
          </>
        )}

        {/* ======================== TAB 3: BANTU ======================== */}
        {tab === "aids" && (
          <>
            {/* Quick Speed Reading & Auto-Scroll Launchers */}
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                onClick={onOpenRsvp}
                className="hr-btn-primary-sm justify-center"
              >
                <Zap className="h-3.5 w-3.5" />
                <span>{tr("Baca cepat")}</span>
              </button>
              <button
                type="button"
                onClick={onToggleAutoScroll}
                className="hr-pill-btn justify-center"
                data-active={autoScrollActive}
                style={{
                  backgroundColor: autoScrollActive
                    ? "var(--hr-selected)"
                    : "var(--hr-bg)",
                }}
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>
                  {autoScrollActive ? tr("Berhenti") : tr("Auto-gulir")}
                </span>
              </button>
            </div>

            {autoScrollActive && (
              <div className="hr-card-inset rounded-2xl p-3">
                <div className="mb-1 flex justify-between text-[11px]">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Kecepatan gulir")}
                  </span>
                  <span className="tabular-nums">
                    {typography.auto_scroll_speed} {tr("px/d")}
                  </span>
                </div>
                <input
                  type="range"
                  min={12}
                  max={180}
                  step={4}
                  value={typography.auto_scroll_speed}
                  onChange={(e) =>
                    onPatchTypography({
                      auto_scroll_speed: Number(e.target.value),
                    })
                  }
                  className="w-full"
                />
              </div>
            )}

            {/* Focus Reading Toggles with Plain-Language Descriptions */}
            <div className="hr-card-inset space-y-3 rounded-2xl p-3.5">
              <div className="flex items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="text-xs font-medium">
                    {tr("Fokus awal kata")}
                  </div>
                  <div
                    className="text-[10.5px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {tr("Menebalkan awal kata agar lebih cepat dipindai")}
                  </div>
                </div>
                <ToggleSwitch
                  checked={typography.bionic_reading}
                  onChange={(next) =>
                    onPatchTypography({ bionic_reading: next })
                  }
                  label={tr("Fokus awal kata")}
                />
              </div>

              <div
                className="border-t pt-3"
                style={{ borderColor: "var(--hr-border-subtle)" }}
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="text-xs font-medium">
                      {tr("Fokus paragraf")}
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {tr("Meredupkan paragraf lain di sekitar bacaan")}
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={typography.paragraph_focus}
                    onChange={(next) =>
                      onPatchTypography({
                        paragraph_focus: next,
                        ...(next ? {} : { paragraph_focus_zen_card: false }),
                      })
                    }
                    label={tr("Fokus paragraf")}
                  />
                </div>

                {typography.paragraph_focus && (
                  <div
                    className="mt-2.5 flex items-center justify-between gap-3 rounded-xl px-2.5 py-2"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  >
                    <span
                      className="text-[11px]"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {tr("Tampilkan sebagai kartu fokus")}
                    </span>
                    <ToggleSwitch
                      checked={Boolean(typography.paragraph_focus_zen_card)}
                      onChange={(next) =>
                        onPatchTypography({ paragraph_focus_zen_card: next })
                      }
                      label={tr("Tampilkan sebagai kartu fokus")}
                    />
                  </div>
                )}
              </div>

              <div
                className="border-t pt-3"
                style={{ borderColor: "var(--hr-border-subtle)" }}
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="text-xs font-medium">
                      {tr("Penggaris baca")}
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {tr("Garis pandu mengikuti baris yang dibaca")}
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={typography.reading_ruler}
                    onChange={(next) =>
                      onPatchTypography({ reading_ruler: next })
                    }
                    label={tr("Penggaris baca")}
                  />
                </div>

                {typography.reading_ruler && (
                  <div className="mt-2.5 space-y-2">
                    <div
                      className="hr-segment-full"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    >
                      {(["stepped", "pointer"] as const).map((m) => (
                        <button
                          key={m}
                          type="button"
                          onClick={() =>
                            onPatchTypography({ reading_ruler_mode: m })
                          }
                          className="hr-segment-btn text-[11px]"
                          data-active={typography.reading_ruler_mode === m}
                        >
                          {m === "stepped"
                            ? tr("Per baris")
                            : tr("Ikuti kursor")}
                        </button>
                      ))}
                    </div>
                    <div className="flex items-center gap-2.5 text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        {tr("Kegelapan")}
                      </span>
                      <input
                        type="range"
                        min={0.15}
                        max={0.8}
                        step={0.05}
                        value={typography.reading_ruler_opacity}
                        onChange={(e) =>
                          onPatchTypography({
                            reading_ruler_opacity: Number(e.target.value),
                          })
                        }
                        className="flex-1"
                      />
                    </div>
                  </div>
                )}
              </div>
            </div>

            {/* Text Category Highlighting */}
            <div className="hr-card-inset space-y-3 rounded-2xl p-3.5">
              <div className="flex items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="text-xs font-medium">
                    {tr("Sorot jenis teks")}
                  </div>
                  <div
                    className="text-[10.5px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {tr("Beri warna pada kutipan, angka, atau nama tokoh")}
                  </div>
                </div>
                <ToggleSwitch
                  checked={typography.text_color.enabled}
                  onChange={(next) =>
                    onPatchTypography({
                      text_color: {
                        ...typography.text_color,
                        enabled: next,
                      },
                    })
                  }
                  label={tr("Sorot jenis teks")}
                />
              </div>

              {typography.text_color.enabled && (
                <>
                  <div className="grid grid-cols-2 gap-2 pt-1 text-[11px]">
                    {(
                      [
                        ["quoted", "Kutipan"],
                        ["bracketed", tr("Dalam kurung")],
                        ["number", tr("Angka")],
                        ["latin", tr("Kata asing")],
                        ["punctuation", tr("Tanda baca")],
                        ["symbol", tr("Simbol")],
                      ] as const
                    ).map(([key, label]) => (
                      <label
                        key={key}
                        className="flex cursor-pointer items-center gap-2"
                      >
                        <input
                          type="checkbox"
                          checked={typography.text_color[key]}
                          onChange={(e) =>
                            onPatchTypography({
                              text_color: {
                                ...typography.text_color,
                                [key]: e.target.checked,
                              },
                            })
                          }
                        />
                        <span>{label}</span>
                      </label>
                    ))}
                  </div>

                  {/* Custom Word Groups Builder */}
                  <div
                    className="space-y-2 border-t pt-3"
                    style={{ borderColor: "var(--hr-border-subtle)" }}
                  >
                    <div
                      className="text-[11px] font-medium"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      {tr("Kelompok kata khusus")}
                    </div>
                    <input
                      value={wgLabel}
                      onChange={(e) => setWgLabel(e.target.value)}
                      placeholder={tr("Label (mis. Nama tokoh)")}
                      className="hr-input w-full px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    />
                    <input
                      value={wgWords}
                      onChange={(e) => setWgWords(e.target.value)}
                      placeholder={tr("Pisahkan dengan koma (Laut, Sunu)")}
                      className="hr-input w-full px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    />
                    <div className="flex flex-wrap gap-1.5 py-0.5">
                      {WORD_GROUP_PALETTE.map((hex) => {
                        const active = wgColor === hex;
                        return (
                          <button
                            key={hex}
                            type="button"
                            onClick={() => setWgColor(hex)}
                            title={hex}
                            className="h-4 w-4 rounded-full transition-transform hover:scale-110"
                            style={{
                              backgroundColor: hex,
                              boxShadow: active
                                ? "0 0 0 2px var(--hr-bg), 0 0 0 3.5px var(--hr-text)"
                                : "none",
                            }}
                          />
                        );
                      })}
                    </div>
                    <div className="flex items-center justify-between pt-0.5 text-[11px]">
                      <label className="flex cursor-pointer items-center gap-1.5">
                        <input
                          type="checkbox"
                          checked={wgWholeWord}
                          onChange={(e) => setWgWholeWord(e.target.checked)}
                        />
                        <span>{tr("Kata utuh")}</span>
                      </label>
                      <button
                        type="button"
                        onClick={handleAddWordGroup}
                        disabled={!wgWords.trim()}
                        className="hr-btn-primary-sm h-7 px-3 text-[11px] disabled:opacity-40"
                      >
                        {tr("Tambah")}
                      </button>
                    </div>

                    {(typography.text_color.word_groups?.length ?? 0) > 0 && (
                      <div className="space-y-1.5 pt-1">
                        {typography.text_color.word_groups.map((grp) => (
                          <div
                            key={grp.id}
                            className="flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-[11px]"
                            style={{ backgroundColor: "var(--hr-surface)" }}
                          >
                            <div className="flex min-w-0 flex-1 items-center gap-2">
                              <input
                                type="checkbox"
                                checked={grp.enabled}
                                onChange={(e) =>
                                  handleToggleWordGroup(
                                    grp.id,
                                    e.target.checked,
                                  )
                                }
                              />
                              <span
                                className="h-2.5 w-2.5 shrink-0 rounded-full"
                                style={{ backgroundColor: grp.color_hex }}
                              />
                              <div className="min-w-0 flex-1 truncate">
                                <span className="font-medium">{grp.label}</span>
                                <span
                                  className="ml-1"
                                  style={{ color: "var(--hr-text-faint)" }}
                                >
                                  ({grp.words.join(", ")})
                                </span>
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={() => handleDeleteWordGroup(grp.id)}
                              className="hr-icon-btn"
                              style={{
                                width: 24,
                                height: 24,
                                color: "var(--hr-red)",
                              }}
                              title={tr("Hapus kelompok")}
                            >
                              <Trash2 className="h-3 w-3" />
                            </button>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </>
              )}
            </div>

            {/* Selection Action */}
            <div>
              <div
                className="mb-1.5 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Aksi saat memilih teks")}
              </div>
              <select
                value={typography.select_action}
                onChange={(e) =>
                  onPatchTypography({
                    select_action: e.target
                      .value as ReaderTypography["select_action"],
                  })
                }
                className="hr-select h-9 w-full px-3 text-xs"
                style={{ backgroundColor: "var(--hr-bg)" }}
              >
                <option value="popover">{tr("Tampilkan menu aksi")}</option>
                <option value="highlight">{tr("Langsung sorot kuning")}</option>
                <option value="note">{tr("Langsung tulis catatan")}</option>
                <option value="copy">{tr("Langsung salin")}</option>
                <option value="search">{tr("Langsung cari di web")}</option>
              </select>
            </div>

            {/* Collapsible Power-User Tools — Zero Clutter on Main View */}
            <details
              open={textRules.length > 0}
              className="hr-card-inset group rounded-2xl p-3"
            >
              <summary className="flex cursor-pointer list-none items-center justify-between text-xs font-medium">
                <span className="flex items-center gap-1.5">
                  <ChevronRight className="h-3.5 w-3.5 transition-transform group-open:rotate-90" />
                  <span>
                    {tr("Aturan ganti & sorot teks")}
                    {textRules.length > 0 ? ` (${textRules.length})` : ""}
                  </span>
                </span>
              </summary>

              <div className="mt-3 space-y-3">
                <form
                  onSubmit={(e) => void handleAddRule(e)}
                  className="space-y-2"
                >
                  <input
                    value={rulePattern}
                    onChange={(e) => setRulePattern(e.target.value)}
                    placeholder={tr("Kata yang dicari…")}
                    className="hr-input w-full px-2.5 py-1.5 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                  <div
                    className="hr-segment-full"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  >
                    {(["replace", "delete", "highlight"] as const).map(
                      (act) => (
                        <button
                          key={act}
                          type="button"
                          onClick={() => setRuleAction(act)}
                          className="hr-segment-btn text-[11px]"
                          data-active={ruleAction === act}
                        >
                          {act === "replace"
                            ? tr("Ganti")
                            : act === "delete"
                              ? tr("Sembunyi")
                              : tr("Sorot")}
                        </button>
                      ),
                    )}
                  </div>
                  {ruleAction === "replace" && (
                    <input
                      value={ruleReplacement}
                      onChange={(e) => setRuleReplacement(e.target.value)}
                      placeholder={tr("Ganti menjadi…")}
                      className="hr-input w-full px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    />
                  )}
                  {ruleAction === "highlight" && (
                    <div className="flex items-center justify-between gap-2 pt-0.5">
                      <div className="flex items-center gap-1.5">
                        {RULE_HIGHLIGHT_SWATCHES.map((hex) => {
                          const active = ruleHighlightColor === hex;
                          return (
                            <button
                              key={hex}
                              type="button"
                              onClick={() => setRuleHighlightColor(hex)}
                              title={hex}
                              className="h-4 w-4 rounded-full transition-transform hover:scale-110"
                              style={{
                                backgroundColor: hex,
                                boxShadow: active
                                  ? "0 0 0 2px var(--hr-bg), 0 0 0 3.5px var(--hr-text)"
                                  : "inset 0 0 0 1px var(--hr-border)",
                              }}
                            />
                          );
                        })}
                      </div>
                      <input
                        type="color"
                        value={ruleHighlightColor}
                        onChange={(e) => setRuleHighlightColor(e.target.value)}
                        title={tr("Pilih warna kustom")}
                        className="h-5 w-6 cursor-pointer border-0 bg-transparent p-0"
                      />
                    </div>
                  )}
                  <input
                    value={ruleName}
                    onChange={(e) => setRuleName(e.target.value)}
                    placeholder={tr("Nama aturan (opsional)")}
                    className="hr-input w-full px-2.5 py-1.5 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                  <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5 text-[11px]">
                    <label className="flex cursor-pointer items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={ruleCaseSensitive}
                        onChange={(e) => setRuleCaseSensitive(e.target.checked)}
                      />
                      <span>{tr("Peka kapital")}</span>
                    </label>
                    <label className="flex cursor-pointer items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={ruleBookOnly}
                        onChange={(e) => setRuleBookOnly(e.target.checked)}
                      />
                      <span>{tr("Buku ini")}</span>
                    </label>
                    <label className="flex cursor-pointer items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={ruleRegex}
                        onChange={(e) => setRuleRegex(e.target.checked)}
                      />
                      <span>{tr("Pola lanjutan")}</span>
                    </label>
                  </div>
                  <button
                    type="submit"
                    disabled={!rulePattern.trim()}
                    className="hr-btn-primary-sm w-full disabled:opacity-45"
                  >
                    {tr("Simpan aturan")}
                  </button>
                </form>

                {textRules.length > 0 && (
                  <div className="space-y-1.5">
                    {textRules.map((rule) => (
                      <div
                        key={rule.id}
                        className="flex items-center justify-between gap-2 rounded-xl p-2 text-xs"
                        style={{ backgroundColor: "var(--hr-surface)" }}
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <input
                              type="checkbox"
                              checked={rule.enabled}
                              onChange={(e) =>
                                void onUpsertTextRule({
                                  ...rule,
                                  enabled: e.target.checked,
                                  updated_at: new Date().toISOString(),
                                })
                              }
                            />
                            {rule.action === "highlight" && (
                              <span
                                className="h-2.5 w-2.5 shrink-0 rounded-full"
                                style={{
                                  backgroundColor:
                                    rule.highlight_color || "#FEF3CD",
                                  boxShadow: "inset 0 0 0 1px var(--hr-border)",
                                }}
                              />
                            )}
                            <span className="truncate font-medium">
                              {rule.name}
                            </span>
                          </div>
                          <div
                            className="mt-0.5 truncate pl-6 text-[11px]"
                            style={{ color: "var(--hr-text-faint)" }}
                          >
                            {rule.pattern}
                            {rule.action === "replace"
                              ? ` → ${rule.replacement}`
                              : rule.action === "delete"
                                ? tr(" (sembunyi)")
                                : tr(" (sorot)")}
                          </div>
                        </div>
                        <button
                          type="button"
                          onClick={() => void onDeleteTextRule(rule.id)}
                          className="hr-icon-btn"
                          style={{
                            width: 24,
                            height: 24,
                            color: "var(--hr-red)",
                          }}
                          title={tr("Hapus aturan")}
                        >
                          <Trash2 className="h-3 w-3" />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </details>

            <details className="hr-card-inset group rounded-2xl p-3">
              <summary className="flex cursor-pointer list-none items-center gap-1.5 text-xs font-medium">
                <ChevronRight className="h-3.5 w-3.5 transition-transform group-open:rotate-90" />
                <span style={{ color: "var(--hr-text-muted)" }}>
                  {tr("Opsi tambahan (aksara & gaya lanjutan)")}
                </span>
              </summary>

              <div className="mt-3 space-y-3">
                <div>
                  <div
                    className="mb-1 text-[11px] font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Konversi aksara Tionghoa")}
                  </div>
                  <select
                    value={typography.zh_convert}
                    onChange={(e) =>
                      onPatchTypography({
                        zh_convert: e.target
                          .value as ReaderTypography["zh_convert"],
                      })
                    }
                    className="hr-select h-8 w-full px-2.5 text-xs"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  >
                    <option value="none">{tr("Nonaktif")}</option>
                    <option value="s2t">{tr("Sederhana → Tradisional")}</option>
                    <option value="t2s">{tr("Tradisional → Sederhana")}</option>
                    <option value="s2tw">{tr("Sederhana → Taiwan")}</option>
                    <option value="s2twp">
                      {tr("Sederhana → Taiwan (Frasa)")}
                    </option>
                    <option value="s2hk">{tr("Sederhana → Hong Kong")}</option>
                  </select>
                </div>

                <div>
                  <div
                    className="mb-1 text-[11px] font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {tr("Gaya lanjutan buku ini")}
                  </div>
                  <textarea
                    rows={3}
                    value={bookOverride?.custom_css ?? ""}
                    onChange={(e) => onUpdateBookCustomCss(e.target.value)}
                    placeholder={tr(
                      "Tambahkan aturan gaya khusus untuk buku ini…",
                    )}
                    className="hr-input font-mono-hr w-full p-2 text-[11px]"
                    style={{ backgroundColor: "var(--hr-surface)" }}
                  />
                </div>
              </div>
            </details>
          </>
        )}
      </div>
    </aside>
  );
}
