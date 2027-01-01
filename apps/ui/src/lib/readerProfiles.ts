/** Portable typography snapshots and gesture preferences. No book text or file paths. */
import type { ReaderTypography } from "./tauri";

export type TapAction = "next" | "previous" | "controls" | "bookmark" | "off";
export type Motion = "none" | "slide" | "curl" | "fade" | "push";
export interface ReaderOptions {
  idlePdfs?: number;
  profiles?: Record<string, Partial<ReaderTypography>>;
  formats?: Record<string, Partial<ReaderTypography>>;
  audio?: {
    unplug?: boolean;
    pronunciation?: string;
    rate?: number;
    voice?: string | null;
    skip?: boolean;
    pauses?: boolean;
  };
  autoSpread?: boolean;
  wordSpace?: number;
  hyphens?: boolean;
  edge?: number;
  left?: TapAction;
  right?: TapAction;
  center?: TapAction;
  double?: TapAction;
  swipe?: boolean;
  brightnessSwipe?: boolean;
  pinch?: boolean;
  chapters?: boolean;
  mouse?: boolean;
  touchpad?: boolean;
  reduced?: boolean;
  schedule?: boolean;
  nightStart?: number;
  nightEnd?: number;
  measure?: number;
}

const profileKeys = [
  "font_family",
  "sub_font_family",
  "font_size_px",
  "line_height",
  "letter_spacing_px",
  "paragraph_spacing_px",
  "margin_horizontal_px",
  "margin_vertical_px",
  "page_gap_px",
  "text_align",
  "view_mode",
  "direction",
  "paragraph_indent",
  "bold_text",
  "italic_text",
  "preset_theme",
  "custom_bg_hex",
  "custom_fg_hex",
  "brightness",
  "reading_ruler",
  "bionic_reading",
  "paragraph_focus",
  "select_action",
  "page_turn_mode",
  "page_turn_sound",
  "page_turn_sound_volume",
  "paper_texture",
  "reading_ruler_mode",
  "reading_ruler_opacity",
  "paragraph_focus_zen_card",
] as const;

type Style = Partial<ReaderTypography>;
const bounds: Record<string, [number, number]> = {
  font_size_px: [12, 36],
  line_height: [1.2, 2.4],
  letter_spacing_px: [-1, 4],
  paragraph_spacing_px: [4, 36],
  margin_horizontal_px: [16, 180],
  margin_vertical_px: [16, 100],
  page_gap_px: [24, 96],
  brightness: [0.35, 1.1],
  page_turn_sound_volume: [0.1, 1],
  reading_ruler_opacity: [0.15, 0.8],
};
const motions: Motion[] = ["curl", "fade", "slide", "push", "none"];
const actions: TapAction[] = [
  "next",
  "previous",
  "controls",
  "bookmark",
  "off",
];
const enums: Record<string, readonly string[]> = {
  direction: ["ltr", "rtl", "verticalrl"],
  text_align: ["left", "justify"],
  view_mode: ["single", "double", "scroll"],
  select_action: ["popover", "highlight", "note", "copy", "search"],
  page_turn_mode: motions,
  reading_ruler_mode: ["pointer", "stepped"],
};
function clamp(n: number, min: number, max: number) {
  return Math.max(min, Math.min(n, max));
}
function safeValue(key: string, value: unknown) {
  if (bounds[key])
    return typeof value === "number" && Number.isFinite(value)
      ? clamp(value, ...bounds[key])
      : undefined;
  if (enums[key])
    return typeof value === "string" && enums[key].includes(value)
      ? value
      : undefined;
  if (key === "custom_bg_hex" || key === "custom_fg_hex")
    return typeof value === "string" &&
      (!value || /^#(?:[a-f\d]{3,4}|[a-f\d]{6}|[a-f\d]{8})$/i.test(value))
      ? value
      : undefined;
  if (
    key === "font_family" ||
    key === "sub_font_family" ||
    key === "preset_theme"
  ) {
    return typeof value === "string" &&
      value.length <= 512 &&
      !/[;{}<>\p{Cc}]|\/\*/u.test(value)
      ? value
      : undefined;
  }
  return typeof value === "boolean" ? value : undefined;
}

// Copy only presentation values. A snapshot must never include another profile,
// a device voice, a book correction or the current PDF mode.
export function captureProfile(source: Style): Style {
  const result: Style = {};
  if (!source || typeof source !== "object") return result;
  for (const key of profileKeys) {
    const value = safeValue(key, source[key]);
    if (value !== undefined) Object.assign(result, { [key]: value });
  }
  const opts = source.reader_options;
  const layout: ReaderOptions = {};
  if (typeof opts?.wordSpace === "number" && Number.isFinite(opts.wordSpace))
    layout.wordSpace = clamp(opts.wordSpace, 0, 12);
  if (typeof opts?.measure === "number" && Number.isFinite(opts.measure))
    layout.measure = clamp(opts.measure, 520, 1160);
  if (typeof opts?.hyphens === "boolean") layout.hyphens = opts.hyphens;
  if (typeof opts?.autoSpread === "boolean")
    layout.autoSpread = opts.autoSpread;
  else if (result.view_mode) layout.autoSpread = false;
  if (Object.keys(layout).length) result.reader_options = layout;
  return result;
}

// A named snapshot also captures implicit defaults. A partial format edit
// must continue inheriting unspecified options from the global style.
export function snapshotProfile(source: ReaderTypography): Style {
  const style = captureProfile(source);
  style.reader_options = {
    wordSpace: 0,
    measure: 860,
    hyphens: true,
    autoSpread: false,
    ...style.reader_options,
  };
  return style;
}

export function validProfileName(
  name: string,
  profiles: Record<string, Style>,
) {
  const normalized = name.trim().normalize("NFKC").toLowerCase();
  const names = Object.keys(profiles);
  return (
    names.length < 24 &&
    normalized.length > 0 &&
    name.trim().length <= 36 &&
    !/[\p{Cc}\u202a-\u202e\u2066-\u2069]/u.test(normalized) &&
    !["__proto__", "constructor", "prototype"].includes(normalized) &&
    !names.some((n) => n.trim().normalize("NFKC").toLowerCase() === normalized)
  );
}

export function spreadEnabled(
  view: ReaderTypography["view_mode"],
  auto: boolean | undefined,
  mobile: boolean,
  width: number,
  height: number,
) {
  return (
    !mobile &&
    width >= 700 &&
    height > 0 &&
    view !== "scroll" &&
    (auto ? width > height : view === "double")
  );
}

function interactionOptions(input?: ReaderOptions) {
  const opts: ReaderOptions = {};
  if (!input) return opts;
  for (const key of [
    "schedule",
    "reduced",
    "swipe",
    "brightnessSwipe",
    "pinch",
    "chapters",
    "mouse",
    "touchpad",
  ] as const)
    if (typeof input[key] === "boolean") opts[key] = input[key];
  for (const key of ["left", "right", "center", "double"] as const) {
    const value = input[key];
    if (value && actions.includes(value)) opts[key] = value;
  }
  for (const key of ["nightStart", "nightEnd"] as const) {
    const v = input[key];
    if (v !== undefined && Number.isInteger(v) && v >= 0 && v <= 23)
      opts[key] = v;
  }
  if (typeof input.edge === "number" && Number.isFinite(input.edge))
    opts.edge = clamp(input.edge, 8, 44);
  return opts;
}

export function mergeStyle<T extends Partial<ReaderTypography>>(
  base: T,
  patch: Partial<ReaderTypography>,
) {
  return {
    ...base,
    ...patch,
    ...(patch.reader_options
      ? { reader_options: { ...base.reader_options, ...patch.reader_options } }
      : {}),
  };
}

// Edit the active format's presentation without affecting other formats.
// Gestures, scheduled paper and other non-profile options stay global.
export function patchForFormat(
  global: ReaderTypography,
  format: string,
  patch: Partial<ReaderTypography>,
) {
  const opts = global.reader_options;
  const style = opts?.formats?.[format];
  if (!style || patch.reader_options?.formats)
    return patch.reader_options
      ? { ...patch, reader_options: { ...opts, ...patch.reader_options } }
      : patch;
  const local = captureProfile(patch);
  const remaining = { ...patch };
  for (const key of profileKeys) delete remaining[key];
  const settings = { ...patch.reader_options };
  delete settings.wordSpace;
  delete settings.measure;
  delete settings.hyphens;
  delete settings.autoSpread;
  return {
    ...remaining,
    reader_options: {
      ...opts,
      ...settings,
      formats: { ...opts.formats, [format]: mergeStyle(style, local) },
    },
  };
}

export function effectiveTypography(
  global: ReaderTypography,
  format: string,
  book?: Partial<ReaderTypography>,
) {
  const style = captureProfile(global.reader_options?.formats?.[format] ?? {});
  const scoped = { ...book };
  for (const key of profileKeys) delete scoped[key];
  const local = captureProfile(book ?? {});
  const base = captureProfile(global);
  const options = global.reader_options;
  return {
    ...global,
    font_family: base.font_family || "serif",
    sub_font_family: base.sub_font_family ?? "",
    custom_bg_hex: base.custom_bg_hex ?? "",
    custom_fg_hex: base.custom_fg_hex ?? "",
    preset_theme: base.preset_theme ?? "",
    ...base,
    ...style,
    ...scoped,
    ...local,
    reader_options: {
      profiles: options?.profiles,
      formats: options?.formats,
      idlePdfs: options?.idlePdfs,
      audio: options?.audio,
      ...interactionOptions(options),
      ...base.reader_options,
      ...style.reader_options,
      ...interactionOptions(book?.reader_options),
      ...local.reader_options,
    },
    text_color: { ...global.text_color, ...book?.text_color },
  };
}

export function isNight(hour: number, from = 20, to = 6) {
  if (![hour, from, to].every((n) => Number.isInteger(n) && n >= 0 && n <= 23))
    return false;
  return from > to ? hour >= from || hour < to : hour >= from && hour < to;
}

export function tapAction(
  position: number,
  options: ReaderOptions,
  mobile: boolean,
  rtl: boolean,
): TapAction {
  if (!Number.isFinite(position) || position < 0 || position > 1) return "off";
  const normalized = interactionOptions(options);
  const edge = (normalized.edge ?? (mobile ? 26 : 14)) / 100;
  if (position < edge) return normalized.left ?? (rtl ? "next" : "previous");
  if (position > 1 - edge)
    return normalized.right ?? (rtl ? "previous" : "next");
  return normalized.center ?? (mobile ? "controls" : "off");
}

export function pageMotion(
  motion: Motion | undefined,
  systemReduced: boolean,
  settings: ReaderOptions,
): Motion {
  return systemReduced || settings.reduced
    ? "none"
    : motion && motions.includes(motion)
      ? motion
      : "curl";
}

const standardPaper = {
  preset_theme: "",
  custom_bg_hex: "",
  custom_fg_hex: "",
  brightness: 1,
  reading_ruler: false,
};
export const readingProfiles: Record<string, Partial<ReaderTypography>> = {
  novel: {
    ...standardPaper,
    font_family: "Literata, Georgia, Cambria, serif",
    font_size_px: 19,
    line_height: 1.8,
    margin_horizontal_px: 72,
    paragraph_indent: true,
    view_mode: "single",
    page_turn_mode: "curl",
  },
  study: {
    ...standardPaper,
    font_size_px: 17,
    line_height: 1.55,
    margin_horizontal_px: 46,
    paragraph_indent: false,
    view_mode: "scroll",
    select_action: "popover",
  },
  language: {
    ...standardPaper,
    font_size_px: 21,
    line_height: 1.95,
    paragraph_spacing_px: 18,
    view_mode: "single",
    select_action: "popover",
  },
  night: {
    ...standardPaper,
    font_size_px: 20,
    line_height: 1.85,
    preset_theme: "charcoal",
    custom_bg_hex: "",
    custom_fg_hex: "",
    brightness: 0.85,
    page_turn_mode: "fade",
  },
  quick: {
    ...standardPaper,
    font_size_px: 19,
    line_height: 1.6,
    reading_ruler: true,
    view_mode: "single",
    page_turn_mode: "none",
  },
};

type Contact = { cx: number; cy: number; distance: number };
export function twoFingerAction(
  start: Contact,
  end: Contact,
  size: number,
  options: ReaderOptions,
) {
  const dx = end.cx - start.cx,
    dy = end.cy - start.cy;
  const spread = Math.abs(end.distance - start.distance);
  if (
    ![dx, dy, spread, size, start.distance].every(Number.isFinite) ||
    start.distance <= 14
  )
    return;
  // A chapter swipe requires parallel fingers. If a disabled pinch is detected
  // it must not fall through to a chapter change.
  if (spread > Math.max(26, start.distance * 0.15)) {
    if (options.pinch && spread > Math.hypot(dx, dy) * 0.65) {
      const font = clamp(
        Math.round((size * end.distance) / start.distance),
        12,
        36,
      );
      if (font !== size) return { font };
    }
    return;
  }
  if (
    options.chapters &&
    Math.abs(dx) > 65 &&
    Math.abs(dx) > Math.abs(dy) * 1.6
  )
    return { chapter: dx < 0 ? 1 : -1 };
}

// Consume one horizontal touchpad gesture including its momentum tail.
// Independent vertical mouse-wheel notches remain usable in page mode.
export function wheelNavigation() {
  let lastTime = -Infinity,
    axis = "",
    distance = 0,
    lastStep = -Infinity,
    sign = 0,
    consumed = false;
  return (
    x: number,
    y: number,
    mode: number,
    time: number,
    enabled: boolean,
    paginated: boolean,
    rtl: boolean,
  ) => {
    if (![x, y, time].every(Number.isFinite) || (!x && !y)) return;
    const horizontal = Math.abs(x) > Math.abs(y);
    if (horizontal ? !enabled || Math.abs(x) <= Math.abs(y) * 1.5 : !paginated)
      return;
    const amount = horizontal ? x : y;
    const nextAxis = horizontal ? "x" : "y";
    if (
      time - lastTime > 180 ||
      axis !== nextAxis ||
      Math.sign(amount) !== sign
    ) {
      consumed = false;
      distance = 0;
    }
    axis = nextAxis;
    sign = Math.sign(amount);
    lastTime = time;
    if (consumed) return "pending";
    distance += amount * (mode === 2 ? 100 : mode === 1 ? 16 : 1);
    if (Math.abs(distance) < (horizontal ? 65 : 32) || time - lastStep < 150)
      return "pending";
    lastStep = time;
    distance = 0;
    consumed = horizontal;
    return sign > 0 !== (horizontal && rtl) ? "next" : "previous";
  };
}

export function brightnessFromDrag(
  x: number,
  y: number,
  height: number,
  initial: number,
) {
  if (
    ![x, y, height, initial].every(Number.isFinite) ||
    height <= 0 ||
    Math.abs(y) < 12 ||
    Math.abs(y) <= Math.abs(x) * 1.35
  )
    return;
  return Math.round(clamp(initial - y / height, 0.35, 1.1) * 100) / 100;
}
