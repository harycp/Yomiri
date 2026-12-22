import { useState } from "react";
import {
  AlignJustify,
  AlignLeft,
  Bold,
  ChevronRight,
  Columns2,
  FileText,
  Italic,
  Minus,
  Plus,
  RotateCcw,
  ScrollText,
  Sparkles,
  Trash2,
  Upload,
  Volume2,
  Zap,
} from "lucide-react";
import { paperSound } from "../../lib/paperAudio";
import { PAPER_PRESET_THEMES } from "../../lib/readingAids";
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

type InspectorTab = "theme" | "layout" | "aids" | "rules";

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

export function TypographyInspector({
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
  const [tab, setTab] = useState<InspectorTab>("theme");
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
      label: `${f.family_name} (Lokal)`,
      value: `'${f.family_name}', serif`,
    })),
  ];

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

  return (
    <aside
      className={
        mobileSheet
          ? "hr-sheet-up hr-safe-bottom flex max-h-[78vh] w-full flex-col overflow-hidden rounded-t-2xl border-t text-xs"
          : "flex w-80 shrink-0 flex-col border-l text-xs"
      }
      style={{
        backgroundColor: mobileSheet ? "var(--hr-elevated)" : "var(--hr-surface)",
        borderColor: mobileSheet ? "var(--hr-border)" : "var(--hr-border-subtle)",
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
            <span className="text-[13px] font-semibold">Tampilan &amp; Baca</span>
            {onClose && (
              <button
                type="button"
                onClick={onClose}
                className="hr-btn-ghost h-8 px-2.5 text-[12px]"
              >
                Selesai
              </button>
            )}
          </div>
        </div>
      )}
      {/* Per-Book Style Override Header */}
      <div
        className="flex h-11 items-center justify-between border-b px-4"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <label className="flex cursor-pointer items-center gap-2 text-xs font-medium">
          <input
            type="checkbox"
            checked={perBookEnabled}
            onChange={(e) => onTogglePerBookOverride(e.target.checked)}
          />
          <span>Gaya khusus buku ini</span>
        </label>
        {perBookEnabled && (
          <button
            type="button"
            onClick={onResetBookOverride}
            title="Kembalikan ke gaya global"
            className="hr-btn-ghost h-7 px-2.5 text-[11px]"
          >
            <RotateCcw className="h-3 w-3" />
            <span>Reset</span>
          </button>
        )}
      </div>

      {/* 4 Segment Tabs */}
      <div className="px-3.5 pt-3 pb-1">
        <div className="hr-segment grid w-full grid-cols-4">
          {(
            [
              { id: "theme", label: "Tema" },
              { id: "layout", label: "Tata letak" },
              { id: "aids", label: "Bantu" },
              { id: "rules", label: "Aturan" },
            ] as { id: InspectorTab; label: string }[]
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className="hr-segment-btn px-1 text-[11px]"
              data-active={tab === t.id}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex flex-1 flex-col gap-5 overflow-y-auto p-4">
        {tab === "theme" && (
          <>
            {/* Workspace Theme */}
            <div>
              <div
                className="mb-2 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Tema ruang kerja
              </div>
              <div className="grid grid-cols-3 gap-2">
                {APP_THEMES.map((t) => {
                  const active = theme === t.id && !typography.preset_theme;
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
                      className="rounded-xl py-2 text-xs font-medium transition-all"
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
            </div>

            {/* 20 Curated Eye-Care Paper Presets */}
            <div>
              <div className="mb-2 flex items-center justify-between">
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Preset kertas baca
                </span>
                {typography.preset_theme && (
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
              <div className="grid grid-cols-4 gap-2">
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
                      className="flex flex-col items-center justify-center rounded-xl py-2 text-[11px] font-semibold transition-all"
                      style={{
                        backgroundColor: preset.bg,
                        color: preset.fg,
                        boxShadow: active
                          ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                          : "inset 0 0 0 1px rgba(128,128,128,0.22)",
                      }}
                    >
                      <span>Aa</span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Custom Background & Text Colors */}
            <div className="grid grid-cols-2 gap-2.5">
              <label className="hr-card-inset flex cursor-pointer items-center justify-between rounded-xl px-3 py-2 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>Latar</span>
                <input
                  type="color"
                  value={typography.custom_bg_hex || "#18181a"}
                  onChange={(e) =>
                    onPatchTypography({
                      custom_bg_hex: e.target.value,
                      preset_theme: "",
                    })
                  }
                  className="h-5 w-6 cursor-pointer border-0 bg-transparent p-0"
                />
              </label>
              <label className="hr-card-inset flex cursor-pointer items-center justify-between rounded-xl px-3 py-2 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>Teks</span>
                <input
                  type="color"
                  value={typography.custom_fg_hex || "#ececef"}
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

            {/* Brightness Dimmer */}
            <div>
              <div className="mb-1.5 flex items-center justify-between">
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Kecerahan halaman
                </span>
                <span className="text-xs font-medium tabular-nums">
                  {Math.round((typography.brightness ?? 1) * 100)}%
                </span>
              </div>
              <input
                type="range"
                min={0.35}
                max={1.1}
                step={0.05}
                value={typography.brightness ?? 1}
                onChange={(e) =>
                  onPatchTypography({ brightness: Number(e.target.value) })
                }
                className="w-full"
              />
            </div>

            {/* Per-Book Custom CSS (Collapsible) */}
            <details
              open={Boolean(bookOverride?.custom_css?.trim())}
              className="hr-card-inset group rounded-xl p-3"
            >
              <summary className="flex cursor-pointer list-none items-center gap-1.5 text-xs font-medium">
                <ChevronRight className="h-3.5 w-3.5 transition-transform group-open:rotate-90" />
                <span style={{ color: "var(--hr-text-muted)" }}>
                  CSS kustom buku ini
                </span>
              </summary>
              <textarea
                rows={4}
                value={bookOverride?.custom_css ?? ""}
                onChange={(e) => onUpdateBookCustomCss(e.target.value)}
                placeholder=".hr-book-scope p { text-indent: 1.5em; }"
                className="hr-input font-mono-hr mt-2.5 w-full p-2.5 text-[11px]"
              />
            </details>
          </>
        )}

        {tab === "layout" && (
          <>
            {/* View Mode */}
            <div>
              <div
                className="mb-2 text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Mode tata letak
              </div>
              <div className="hr-segment grid w-full grid-cols-3">
                {(
                  [
                    {
                      id: "single",
                      label: "Tunggal",
                      icon: <FileText className="h-3.5 w-3.5" />,
                    },
                    {
                      id: "double",
                      label: "Dua",
                      icon: <Columns2 className="h-3.5 w-3.5" />,
                    },
                    {
                      id: "scroll",
                      label: "Gulir",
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
                    onClick={() => onPatchTypography({ view_mode: mode.id })}
                    className="hr-segment-btn"
                    data-active={typography.view_mode === mode.id}
                  >
                    {mode.icon}
                    <span>{mode.label}</span>
                  </button>
                ))}
              </div>
            </div>

            {/* Page Turn Animation & Tactile Paper Sound */}
            <div className="space-y-3 border-t pt-3" style={{ borderColor: "var(--hr-border-subtle)" }}>
              <div>
                <div
                  className="mb-2 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Animasi balik halaman
                </div>
                <div className="hr-segment grid w-full grid-cols-3">
                  {(
                    [
                      { id: "curl", label: "Gulung" },
                      { id: "slide", label: "Geser" },
                      { id: "none", label: "Mati" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => onPatchTypography({ page_turn_mode: opt.id })}
                      className="hr-segment-btn"
                      data-active={(typography.page_turn_mode ?? "curl") === opt.id}
                    >
                      <span>{opt.label}</span>
                    </button>
                  ))}
                </div>
              </div>

              <label className="flex cursor-pointer items-center gap-2 text-xs">
                <input
                  type="checkbox"
                  checked={typography.paper_texture ?? true}
                  onChange={(e) =>
                    onPatchTypography({ paper_texture: e.target.checked })
                  }
                />
                <span>Nuansa kertas &amp; punggung buku</span>
              </label>

              <div className="space-y-2">
                <label className="flex cursor-pointer items-center gap-2 text-xs">
                  <input
                    type="checkbox"
                    checked={typography.page_turn_sound ?? true}
                    onChange={(e) => {
                      const next = e.target.checked;
                      onPatchTypography({ page_turn_sound: next });
                      if (next) {
                        paperSound.playTurn({
                          direction: "forward",
                          volume: typography.page_turn_sound_volume ?? 0.55,
                        });
                      }
                    }}
                  />
                  <Volume2
                    className="h-3.5 w-3.5"
                    style={{ color: "var(--hr-text-muted)" }}
                  />
                  <span>Suara membalik halaman</span>
                </label>

                {(typography.page_turn_sound ?? true) && (
                  <div className="pl-6">
                    <div className="mb-1 flex justify-between text-[11px]">
                      <span style={{ color: "var(--hr-text-muted)" }}>
                        Volume suara kertas
                      </span>
                      <span className="tabular-nums">
                        {Math.round((typography.page_turn_sound_volume ?? 0.55) * 100)}%
                      </span>
                    </div>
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
                          volume: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      className="w-full"
                    />
                  </div>
                )}
              </div>
            </div>

            {/* Font Family + Fallback + Local Custom Font Import */}
            <div className="space-y-3">
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <span
                    className="text-xs font-medium"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Jenis huruf utama
                  </span>
                  <button
                    type="button"
                    onClick={() => void onImportCustomFont()}
                    className="hr-btn-ghost h-6 px-2 text-[11px]"
                  >
                    <Upload className="h-3 w-3" />
                    <span>Impor font</span>
                  </button>
                </div>
                <select
                  value={typography.font_family}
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
              </div>

              <div>
                <div
                  className="mb-1.5 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Font cadangan
                </div>
                <select
                  value={typography.sub_font_family ?? ""}
                  onChange={(e) =>
                    onPatchTypography({ sub_font_family: e.target.value })
                  }
                  className="hr-select h-9 w-full px-3 text-xs"
                  style={{ backgroundColor: "var(--hr-bg)" }}
                >
                  <option value="">Otomatis (Default Sistem)</option>
                  {allFonts.map((f) => (
                    <option key={`sub-${f.label}`} value={f.value}>
                      {f.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="grid grid-cols-3 gap-1.5 pt-0.5">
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
                  <Bold className="h-3.5 w-3.5" />
                  <span>Tebal</span>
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
                  <Italic className="h-3.5 w-3.5" />
                  <span>Miring</span>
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
                  Indentasi
                </button>
              </div>
            </div>

            {/* Font Size */}
            <div>
              <div className="mb-1.5 flex items-center justify-between">
                <span
                  className="text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Ukuran huruf
                </span>
                <span className="text-xs font-medium tabular-nums">
                  {Math.round(typography.font_size_px)} px
                </span>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({
                      font_size_px: Math.max(12, typography.font_size_px - 1),
                    })
                  }
                  className="hr-icon-btn"
                  style={{
                    width: 28,
                    height: 28,
                    backgroundColor: "var(--hr-bg)",
                  }}
                >
                  <Minus className="h-3.5 w-3.5" />
                </button>
                <input
                  type="range"
                  min={12}
                  max={36}
                  step={1}
                  value={typography.font_size_px}
                  onChange={(e) =>
                    onPatchTypography({ font_size_px: Number(e.target.value) })
                  }
                  className="flex-1"
                />
                <button
                  type="button"
                  onClick={() =>
                    onPatchTypography({
                      font_size_px: Math.min(36, typography.font_size_px + 1),
                    })
                  }
                  className="hr-icon-btn"
                  style={{
                    width: 28,
                    height: 28,
                    backgroundColor: "var(--hr-bg)",
                  }}
                >
                  <Plus className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            {/* Sliders */}
            <div className="space-y-3">
              <div>
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Spasi baris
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
                    onPatchTypography({ line_height: Number(e.target.value) })
                  }
                  className="w-full"
                />
              </div>

              <div>
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Spasi huruf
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

              <div>
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Jarak paragraf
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
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Margin samping
                  </span>
                  <span className="tabular-nums">
                    {Math.round(typography.margin_horizontal_px)} px
                  </span>
                </div>
                <input
                  type="range"
                  min={16}
                  max={140}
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
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Margin atas & bawah
                  </span>
                  <span className="tabular-nums">
                    {Math.round(typography.margin_vertical_px)} px
                  </span>
                </div>
                <input
                  type="range"
                  min={12}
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

              {typography.view_mode === "double" && (
                <div>
                  <div className="mb-1 flex justify-between text-xs">
                    <span style={{ color: "var(--hr-text-muted)" }}>
                      Jarak antar kolom
                    </span>
                    <span className="tabular-nums">
                      {Math.round(typography.page_gap_px)} px
                    </span>
                  </div>
                  <input
                    type="range"
                    min={24}
                    max={80}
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
            </div>

            {/* Alignment & Direction */}
            <div className="space-y-2">
              <div className="hr-segment grid w-full grid-cols-2">
                <button
                  type="button"
                  onClick={() => onPatchTypography({ text_align: "left" })}
                  className="hr-segment-btn"
                  data-active={typography.text_align === "left"}
                >
                  <AlignLeft className="h-3.5 w-3.5" />
                  <span>Rata kiri</span>
                </button>
                <button
                  type="button"
                  onClick={() => onPatchTypography({ text_align: "justify" })}
                  className="hr-segment-btn"
                  data-active={typography.text_align === "justify"}
                >
                  <AlignJustify className="h-3.5 w-3.5" />
                  <span>Rata kanan-kiri</span>
                </button>
              </div>
              <div className="hr-segment grid w-full grid-cols-3">
                {(
                  [
                    { id: "ltr", label: "LTR" },
                    { id: "rtl", label: "RTL" },
                    { id: "verticalrl", label: "Vertikal" },
                  ] as { id: WritingDirection; label: string }[]
                ).map((dir) => (
                  <button
                    key={dir.id}
                    type="button"
                    onClick={() => onPatchTypography({ direction: dir.id })}
                    className="hr-segment-btn"
                    data-active={typography.direction === dir.id}
                  >
                    {dir.label}
                  </button>
                ))}
              </div>
            </div>
          </>
        )}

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
                <span>Baca cepat</span>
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
                <span>{autoScrollActive ? "Berhenti" : "Auto-gulir"}</span>
              </button>
            </div>

            {autoScrollActive && (
              <div>
                <div className="mb-1 flex justify-between text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    Kecepatan gulir
                  </span>
                  <span className="tabular-nums">
                    {typography.auto_scroll_speed} px/d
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

            {/* Toggle Controls */}
            <div className="hr-card-inset space-y-3 rounded-xl p-3.5">
              <label className="flex cursor-pointer items-center justify-between">
                <span>Bionic Reading</span>
                <input
                  type="checkbox"
                  checked={typography.bionic_reading}
                  onChange={(e) =>
                    onPatchTypography({ bionic_reading: e.target.checked })
                  }
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Fokus paragraf</span>
                <input
                  type="checkbox"
                  checked={typography.paragraph_focus}
                  onChange={(e) =>
                    onPatchTypography({
                      paragraph_focus: e.target.checked,
                      ...(e.target.checked
                        ? {}
                        : { paragraph_focus_zen_card: false }),
                    })
                  }
                />
              </label>

              {typography.paragraph_focus && (
                <label
                  className="flex cursor-pointer items-center justify-between border-t pt-2.5 pl-2"
                  style={{
                    borderColor: "var(--hr-border-subtle)",
                    color: "var(--hr-text-muted)",
                  }}
                >
                  <span>Mode Kartu Zen</span>
                  <input
                    type="checkbox"
                    checked={Boolean(typography.paragraph_focus_zen_card)}
                    onChange={(e) =>
                      onPatchTypography({
                        paragraph_focus_zen_card: e.target.checked,
                      })
                    }
                  />
                </label>
              )}

              <label className="flex cursor-pointer items-center justify-between">
                <span>Penggaris baca</span>
                <input
                  type="checkbox"
                  checked={typography.reading_ruler}
                  onChange={(e) =>
                    onPatchTypography({ reading_ruler: e.target.checked })
                  }
                />
              </label>

              {typography.reading_ruler && (
                <div
                  className="space-y-2.5 border-t pt-2.5"
                  style={{ borderColor: "var(--hr-border-subtle)" }}
                >
                  <div
                    className="hr-segment grid w-full grid-cols-2"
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
                        {m === "stepped" ? "Per baris" : "Ikuti kursor"}
                      </button>
                    ))}
                  </div>
                  <div className="flex items-center gap-2.5 text-[11px]">
                    <span style={{ color: "var(--hr-text-muted)" }}>
                      Kegelapan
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

            {/* Semantic Text Coloring */}
            <div className="hr-card-inset space-y-3 rounded-xl p-3.5">
              <label className="flex cursor-pointer items-center justify-between font-medium">
                <span>Pewarnaan semantik teks</span>
                <input
                  type="checkbox"
                  checked={typography.text_color.enabled}
                  onChange={(e) =>
                    onPatchTypography({
                      text_color: {
                        ...typography.text_color,
                        enabled: e.target.checked,
                      },
                    })
                  }
                />
              </label>

              {typography.text_color.enabled && (
                <>
                  <div className="grid grid-cols-2 gap-2 pt-1 text-[11px]">
                    {(
                      [
                        ["quoted", "Kutipan"],
                        ["bracketed", "Dalam kurung"],
                        ["number", "Angka"],
                        ["latin", "Kata Latin"],
                        ["punctuation", "Tanda baca"],
                        ["symbol", "Simbol"],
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
                      Grup kata kustom
                    </div>
                    <input
                      value={wgLabel}
                      onChange={(e) => setWgLabel(e.target.value)}
                      placeholder="Label grup (mis. Tokoh)"
                      className="hr-input w-full px-2.5 py-1.5 text-xs"
                      style={{ backgroundColor: "var(--hr-surface)" }}
                    />
                    <input
                      value={wgWords}
                      onChange={(e) => setWgWords(e.target.value)}
                      placeholder="Kata dipisah koma (Sherlock, Watson)"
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
                        <span>Kata utuh</span>
                      </label>
                      <button
                        type="button"
                        onClick={handleAddWordGroup}
                        disabled={!wgWords.trim()}
                        className="hr-btn-primary-sm h-7 px-3 text-[11px] disabled:opacity-40"
                      >
                        Tambah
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
                              title="Hapus grup"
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

            {/* Chinese S2T / T2S Converter & Selection Action */}
            <div className="space-y-3">
              <div>
                <div
                  className="mb-1.5 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Konversi aksara Tionghoa
                </div>
                <select
                  value={typography.zh_convert}
                  onChange={(e) =>
                    onPatchTypography({
                      zh_convert: e.target
                        .value as ReaderTypography["zh_convert"],
                    })
                  }
                  className="hr-select h-9 w-full px-3 text-xs"
                  style={{ backgroundColor: "var(--hr-bg)" }}
                >
                  <option value="none">Nonaktif</option>
                  <option value="s2t">Sederhana → Tradisional</option>
                  <option value="t2s">Tradisional → Sederhana</option>
                  <option value="s2tw">Sederhana → Taiwan</option>
                  <option value="s2twp">Sederhana → Taiwan (Frasa)</option>
                  <option value="s2hk">Sederhana → Hong Kong</option>
                </select>
              </div>

              <div>
                <div
                  className="mb-1.5 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Aksi saat memilih teks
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
                  <option value="popover">Tampilkan menu aksi</option>
                  <option value="highlight">Langsung sorot kuning</option>
                  <option value="note">Langsung tulis catatan</option>
                  <option value="copy">Langsung salin</option>
                  <option value="search">Langsung cari di web</option>
                </select>
              </div>
            </div>
          </>
        )}

        {tab === "rules" && (
          <>
            <form
              onSubmit={(e) => void handleAddRule(e)}
              className="hr-card-inset space-y-2.5 rounded-xl p-3.5"
            >
              <div
                className="text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Tambah aturan teks
              </div>
              <input
                value={ruleName}
                onChange={(e) => setRuleName(e.target.value)}
                placeholder="Nama aturan (opsional)"
                className="hr-input w-full px-2.5 py-1.5 text-xs"
                style={{ backgroundColor: "var(--hr-surface)" }}
              />
              <input
                value={rulePattern}
                onChange={(e) => setRulePattern(e.target.value)}
                placeholder="Kata atau pola Regex…"
                className="hr-input w-full px-2.5 py-1.5 text-xs"
                style={{ backgroundColor: "var(--hr-surface)" }}
              />
              <div
                className="hr-segment grid w-full grid-cols-3"
                style={{ backgroundColor: "var(--hr-surface)" }}
              >
                {(["replace", "delete", "highlight"] as const).map((act) => (
                  <button
                    key={act}
                    type="button"
                    onClick={() => setRuleAction(act)}
                    className="hr-segment-btn text-[11px]"
                    data-active={ruleAction === act}
                  >
                    {act === "replace"
                      ? "Ganti"
                      : act === "delete"
                        ? "Sembunyi"
                        : "Sorot"}
                  </button>
                ))}
              </div>
              {ruleAction === "replace" && (
                <input
                  value={ruleReplacement}
                  onChange={(e) => setRuleReplacement(e.target.value)}
                  placeholder="Teks pengganti…"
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
                    title="Pilih warna kustom"
                    className="h-5 w-6 cursor-pointer border-0 bg-transparent p-0"
                  />
                </div>
              )}
              <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5 text-[11px]">
                <label className="flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ruleRegex}
                    onChange={(e) => setRuleRegex(e.target.checked)}
                  />
                  <span>Regex</span>
                </label>
                <label className="flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ruleCaseSensitive}
                    onChange={(e) => setRuleCaseSensitive(e.target.checked)}
                  />
                  <span>Peka kapital</span>
                </label>
                <label className="flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={ruleBookOnly}
                    onChange={(e) => setRuleBookOnly(e.target.checked)}
                  />
                  <span>Buku ini</span>
                </label>
              </div>
              <button type="submit" className="hr-btn-primary-sm w-full">
                Simpan Aturan
              </button>
            </form>

            <div className="space-y-2">
              {textRules.length === 0 ? (
                <div
                  className="py-6 text-center text-xs"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  Belum ada aturan teks aktif.
                </div>
              ) : (
                textRules.map((rule) => (
                  <div
                    key={rule.id}
                    className="hr-card-inset flex items-center justify-between gap-2 rounded-xl p-2.5 text-xs"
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
                        {rule.case_sensitive && (
                          <span
                            className="shrink-0 rounded-full px-1.5 py-0.5 text-[10px]"
                            style={{
                              backgroundColor: "var(--hr-surface)",
                              color: "var(--hr-text-muted)",
                            }}
                            title="Peka Huruf Kapital"
                          >
                            Aa
                          </span>
                        )}
                      </div>
                      <div
                        className="mt-1 truncate pl-6 text-[11px]"
                        style={{ color: "var(--hr-text-faint)" }}
                      >
                        {rule.pattern}
                        {rule.action === "replace"
                          ? ` → ${rule.replacement}`
                          : ` [${rule.action}]`}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => void onDeleteTextRule(rule.id)}
                      className="hr-icon-btn"
                      style={{
                        width: 26,
                        height: 26,
                        color: "var(--hr-red)",
                      }}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))
              )}
            </div>
          </>
        )}
      </div>
    </aside>
  );
}
