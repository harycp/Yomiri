/**
 * Phase 2 Reading Aids & Curated Paper Preset Themes Engine.
 *
 * Enforces the strict Anti-Drift Transformation Pipeline order:
 *   Stage 1: Chinese S2T / T2S / S2TW / S2TWP / S2HK via full OpenCC tables
 *            - Same-length conversions update text nodes with WeakMap revert.
 *            - Length-changing phrase conversions (e.g. s2twp `用户→使用者`) wrap
 *              using `font-size: 0` + `::after` so UTF-16 offsets NEVER drift!
 *   Stage 2: Text Rules (regex try/catch, book_id scope enforced, font-size:0 + ::after
 *            preserving parent computed font-size via `--hr-replace-font-size`)
 *   Stage 3: Text Color (Unicode codePointAt, Latin-dominant >= 90% auto-disables latin)
 *   Stage 4: Bionic Reading (non-CJK alphabetic words; instant unwrap + normalize)
 *   Stage 5: User Highlights (executed LAST by highlightEngine.ts via zero-DOM CSS.highlights)
 *
 * Also provides:
 * - 20 curated eye-care paper preset themes (`PAPER_PRESET_THEMES`)
 * - RSVP Speed Reading chapter tokenizer with ORP focal index & punctuation multipliers
 * - Visual line & vertical-rl column clusterer for the stepped Reading Ruler
 */

import type { TextColorConfig, TextRule } from "./tauri";

export type ZhConvertMode = "none" | "s2t" | "t2s" | "s2tw" | "s2twp" | "s2hk";

export interface PaperPresetTheme {
  id: string;
  name: string;
  bg: string;
  fg: string;
  isDark: boolean;
}

export const PAPER_PRESET_THEMES: PaperPresetTheme[] = [
  {
    id: "obsidian",
    name: "Obsidian",
    bg: "#18181a",
    fg: "#ececef",
    isDark: true,
  },
  {
    id: "midnight_ink",
    name: "Midnight Ink",
    bg: "#13161c",
    fg: "#cfd6e0",
    isDark: true,
  },
  {
    id: "charcoal",
    name: "Charcoal",
    bg: "#222426",
    fg: "#d8d8d8",
    isDark: true,
  },
  {
    id: "oled_night",
    name: "OLED Pure",
    bg: "#090a0d",
    fg: "#c8cdd5",
    isDark: true,
  },
  {
    id: "nordic_slate",
    name: "Nordic Slate",
    bg: "#242933",
    fg: "#d8dee9",
    isDark: true,
  },
  {
    id: "forest_night",
    name: "Forest Night",
    bg: "#1a221d",
    fg: "#d3dfd5",
    isDark: true,
  },
  {
    id: "espresso",
    name: "Espresso",
    bg: "#231d19",
    fg: "#dfd5c9",
    isDark: true,
  },
  {
    id: "paper_pure",
    name: "Pure Paper",
    bg: "#ffffff",
    fg: "#1f2328",
    isDark: false,
  },
  {
    id: "paper_soft",
    name: "Soft Ivory",
    bg: "#faf8f5",
    fg: "#2a2723",
    isDark: false,
  },
  {
    id: "warm_sepia",
    name: "Warm Sepia",
    bg: "#f4efe6",
    fg: "#322a22",
    isDark: false,
  },
  {
    id: "parchment",
    name: "Parchment",
    bg: "#efe5d1",
    fg: "#3b2e20",
    isDark: false,
  },
  {
    id: "sandstone",
    name: "Sandstone",
    bg: "#ece4d8",
    fg: "#2f2923",
    isDark: false,
  },
  {
    id: "sage_eye",
    name: "Sage Eye-Care",
    bg: "#e6f0e6",
    fg: "#1f3023",
    isDark: false,
  },
  {
    id: "matcha_mist",
    name: "Matcha Mist",
    bg: "#dfeadf",
    fg: "#243326",
    isDark: false,
  },
  {
    id: "eink_day",
    name: "E-Ink Day",
    bg: "#f0f0ee",
    fg: "#161616",
    isDark: false,
  },
  {
    id: "eink_warm",
    name: "E-Ink Warm",
    bg: "#e8e4da",
    fg: "#24211c",
    isDark: false,
  },
  {
    id: "sky_breeze",
    name: "Sky Breeze",
    bg: "#ebf2f8",
    fg: "#1d2c3a",
    isDark: false,
  },
  {
    id: "lavender_haze",
    name: "Lavender Haze",
    bg: "#f2eff7",
    fg: "#2c2438",
    isDark: false,
  },
  {
    id: "peach_cream",
    name: "Peach Cream",
    bg: "#fbf0e6",
    fg: "#3a281e",
    isDark: false,
  },
  {
    id: "solarized_cream",
    name: "Solarized Cream",
    bg: "#fdf6e3",
    fg: "#475559",
    isDark: false,
  },
];

export function findPaperPreset(id: string): PaperPresetTheme | null {
  if (!id) return null;
  return PAPER_PRESET_THEMES.find((p) => p.id === id) ?? null;
}

// ============================================================================
// Stage 1: Full OpenCC Chinese S2T / T2S / S2TW / S2TWP / S2HK (Anti-Drift)
// ============================================================================

const CONVERTER_CACHE = new Map<
  Exclude<ZhConvertMode, "none">,
  (s: string) => string
>();
const ORIGINAL_TEXT_CACHE = new WeakMap<Text, string>();

export async function prepareConversion(mode: Exclude<ZhConvertMode, "none">) {
  if (CONVERTER_CACHE.has(mode)) return;
  const OpenCC = mode === "t2s" ? await import("opencc-js/t2cn") : await import("opencc-js/cn2t");
  let converter: (s: string) => string;
  switch (mode) {
    case "s2t":
      converter = OpenCC.Converter({ from: "cn", to: "t" });
      break;
    case "t2s":
      converter = OpenCC.Converter({ from: "t", to: "cn" });
      break;
    case "s2tw":
      converter = OpenCC.Converter({ from: "cn", to: "tw" });
      break;
    case "s2twp":
      converter = OpenCC.Converter({ from: "cn", to: "twp" });
      break;
    case "s2hk":
      converter = OpenCC.Converter({ from: "cn", to: "hk" });
      break;
  }
  CONVERTER_CACHE.set(mode, converter);
}

function shouldSkipAidsElement(el: Element | null, root: HTMLElement): boolean {
  let cur: Element | null = el;
  while (cur && cur !== root) {
    const tag = cur.tagName;
    if (
      tag === "SCRIPT" ||
      tag === "STYLE" ||
      tag === "CODE" ||
      tag === "PRE" ||
      tag === "SVG" ||
      tag === "MATH" ||
      tag === "RUBY" ||
      tag === "RT" ||
      tag === "RP"
    ) {
      return true;
    }
    if (
      cur.classList.contains("hr-text-rule-replace") ||
      cur.classList.contains("hr-text-rule-delete")
    ) {
      return true;
    }
    cur = cur.parentElement;
  }
  return false;
}

function getComputedParentFontSize(el: Element | null): string | null {
  if (!el) return null;
  try {
    const fs = window.getComputedStyle(el).fontSize;
    if (fs && fs !== "0px") return fs;
  } catch {
    // Ignore detached element
  }
  return null;
}

/**
 * Reverts ALL visual DOM decorations injected by the Reading Aids pipeline cleanly
 * back to pristine text nodes so `highlightEngine.ts` offsets remain 100% invariant.
 */
export function revertReadingAidsPipeline(root: HTMLElement): void {
  const wrapped = root.querySelectorAll(
    ".hr-bionic-word, .hr-bionic-bold, .hr-text-color, .hr-text-rule-replace, .hr-text-rule-delete, .hr-text-rule-highlight",
  );
  wrapped.forEach((el) => {
    const parent = el.parentNode;
    if (!parent) return;
    while (el.firstChild) {
      parent.insertBefore(el.firstChild, el);
    }
    parent.removeChild(el);
  });

  // Restore any same-length S2T/T2S converted text nodes from WeakMap before normalizing
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let cur = walker.nextNode() as Text | null;
  while (cur) {
    const orig = ORIGINAL_TEXT_CACHE.get(cur);
    if (orig !== undefined) {
      cur.nodeValue = orig;
      ORIGINAL_TEXT_CACHE.delete(cur);
    }
    cur = walker.nextNode() as Text | null;
  }

  root.normalize();
}

/**
 * Stage 1: Full OpenCC Chinese S2T/T2S/S2TW/S2TWP/S2HK.
 * - Strictly preserves UTF-16 text length across the entire DOM!
 * - Same-length character conversions update `nodeValue` directly with WeakMap revert.
 * - Length-changing phrase conversions (e.g. `用户 → 使用者` in `s2twp`) wrap the minimal
 *   changed span in `.hr-text-rule-replace` (`font-size: 0` + `::after`) so DOM character
 *   offsets NEVER shift!
 */
export function applyZhConvertStage(
  root: HTMLElement,
  mode: ZhConvertMode,
): void {
  if (mode === "none") return;
  const convert = CONVERTER_CACHE.get(mode);
  if (!convert) return;
  const cjkRegex = /[\u3400-\u9fff\uf900-\ufaff]/;

  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  let cur = walker.nextNode() as Text | null;
  while (cur) {
    if (!shouldSkipAidsElement(cur.parentElement, root)) {
      const val = cur.nodeValue ?? "";
      if (val.length > 0 && cjkRegex.test(val)) {
        nodes.push(cur);
      }
    }
    cur = walker.nextNode() as Text | null;
  }

  for (const node of nodes) {
    const val = node.nodeValue ?? "";
    const converted = convert(val);
    if (converted === val) continue;

    if (converted.length === val.length) {
      // Pure 1-to-1 same UTF-16 length: zero offset drift!
      if (!ORIGINAL_TEXT_CACHE.has(node)) {
        ORIGINAL_TEXT_CACHE.set(node, val);
      }
      node.nodeValue = converted;
    } else {
      // Phrase conversion changed UTF-16 length: isolate minimal changed span via ::after
      let prefixLen = 0;
      const minLen = Math.min(val.length, converted.length);
      while (prefixLen < minLen && val[prefixLen] === converted[prefixLen]) {
        prefixLen += 1;
      }
      let suffixLen = 0;
      while (
        suffixLen < minLen - prefixLen &&
        val[val.length - 1 - suffixLen] ===
          converted[converted.length - 1 - suffixLen]
      ) {
        suffixLen += 1;
      }

      const origPrefix = val.slice(0, prefixLen);
      const origMiddle = val.slice(prefixLen, val.length - suffixLen);
      const origSuffix = val.slice(val.length - suffixLen);
      const convMiddle = converted.slice(
        prefixLen,
        converted.length - suffixLen,
      );

      const parentFontSize = getComputedParentFontSize(node.parentElement);
      const frag = document.createDocumentFragment();
      if (origPrefix.length > 0) {
        frag.appendChild(document.createTextNode(origPrefix));
      }
      const span = document.createElement("span");
      span.className = "hr-text-rule-replace";
      span.setAttribute("data-replacement", convMiddle);
      if (parentFontSize) {
        span.style.setProperty("--hr-replace-font-size", parentFontSize);
      }
      span.textContent = origMiddle;
      frag.appendChild(span);
      if (origSuffix.length > 0) {
        frag.appendChild(document.createTextNode(origSuffix));
      }
      node.parentNode?.replaceChild(frag, node);
    }
  }
}

/**
 * Stage 2: Text Replacement / Deletion / Highlight Rules.
 * - Strictly enforces `book_id` scoping (`rule.book_id == null || rule.book_id === bookId`).
 * - Wraps regex compilation in `try/catch` so invalid user patterns never crash the reader.
 * - Uses CSS `font-size: 0` + `data-replacement` (`::after`) preserving computed parent font-size
 *   so original text stays intact for copy/anchors and headings keep exact typography!
 */
export function applyTextRulesStage(
  root: HTMLElement,
  rules: TextRule[],
  bookId: string,
): void {
  const activeRules = rules.filter(
    (r) =>
      r.enabled &&
      !r.deleted_at &&
      r.pattern.length > 0 &&
      (!r.book_id || r.book_id === bookId),
  );
  if (activeRules.length === 0) return;

  const compiled: { rule: TextRule; regex: RegExp }[] = [];
  for (const rule of activeRules) {
    try {
      const flags = rule.case_sensitive ? "g" : "gi";
      const src = rule.is_regex
        ? rule.pattern
        : rule.pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      compiled.push({ rule, regex: new RegExp(src, flags) });
    } catch {
      // Skip malformed regex safely
    }
  }
  if (compiled.length === 0) return;

  for (const { rule, regex } of compiled) {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    let cur = walker.nextNode() as Text | null;
    while (cur) {
      if (!shouldSkipAidsElement(cur.parentElement, root)) {
        nodes.push(cur);
      }
      cur = walker.nextNode() as Text | null;
    }

    for (const node of nodes) {
      const text = node.nodeValue ?? "";
      regex.lastIndex = 0;
      if (!regex.test(text)) continue;
      regex.lastIndex = 0;

      const parentFontSize =
        rule.action === "replace"
          ? getComputedParentFontSize(node.parentElement)
          : null;

      const frag = document.createDocumentFragment();
      let lastIdx = 0;
      let match: RegExpExecArray | null = regex.exec(text);
      let guard = 0;

      while (match && guard < 500) {
        guard += 1;
        if (match[0].length === 0) {
          regex.lastIndex += 1;
          match = regex.exec(text);
          continue;
        }
        if (match.index > lastIdx) {
          frag.appendChild(
            document.createTextNode(text.slice(lastIdx, match.index)),
          );
        }

        const span = document.createElement("span");
        span.textContent = match[0];
        if (rule.action === "delete") {
          span.className = "hr-text-rule-delete";
        } else if (rule.action === "replace") {
          span.className = "hr-text-rule-replace";
          span.setAttribute("data-replacement", rule.replacement);
          if (parentFontSize) {
            span.style.setProperty("--hr-replace-font-size", parentFontSize);
          }
        } else {
          span.className = "hr-text-rule-highlight";
          if (rule.highlight_color) {
            span.style.backgroundColor = rule.highlight_color;
          }
        }
        frag.appendChild(span);

        lastIdx = match.index + match[0].length;
        match = regex.exec(text);
      }

      if (lastIdx < text.length) {
        frag.appendChild(document.createTextNode(text.slice(lastIdx)));
      }
      node.parentNode?.replaceChild(frag, node);
    }
  }
}

/**
 * Stage 3: Semantic Text Coloring (6 Unicode categories + custom word groups).
 * - Uses `codePointAt` for safe surrogate-pair handling.
 * - Detects Latin-dominant prose (`>= 90%` Latin letters) and automatically disables
 *   the `latin` category to prevent rainbow-coloring entire English/Indonesian novels!
 */
export function applyTextColorStage(
  root: HTMLElement,
  config: TextColorConfig,
): void {
  if (!config.enabled) return;

  const fullSample = (root.textContent ?? "").slice(0, 6000);
  let letterCount = 0;
  let latinCount = 0;
  for (const ch of fullSample) {
    const cp = ch.codePointAt(0) ?? 0;
    const isAsciiLetter =
      (cp >= 0x41 && cp <= 0x5a) || (cp >= 0x61 && cp <= 0x7a);
    const isLatinExt = cp >= 0xc0 && cp <= 0x24f;
    const isCjk =
      (cp >= 0x4e00 && cp <= 0x9fff) ||
      (cp >= 0x3040 && cp <= 0x30ff) ||
      (cp >= 0xac00 && cp <= 0xd7af);
    if (isAsciiLetter || isLatinExt) {
      latinCount += 1;
      letterCount += 1;
    } else if (isCjk) {
      letterCount += 1;
    }
  }
  const isLatinDominant = letterCount > 0 && latinCount / letterCount >= 0.9;
  const effectiveLatin = config.latin && !isLatinDominant;

  const patterns: { regex: RegExp; color: string; cls: string }[] = [];

  // Custom word groups first (highest priority)
  for (const group of config.word_groups) {
    if (!group.enabled || group.words.length === 0) continue;
    const escaped = group.words
      .map((w) => w.trim())
      .filter(Boolean)
      .map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (escaped.length === 0) continue;
    const src = group.whole_word
      ? `\\b(${escaped.join("|")})\\b`
      : `(${escaped.join("|")})`;
    try {
      patterns.push({
        regex: new RegExp(src, "gi"),
        color: group.color_hex,
        cls: "hr-text-color",
      });
    } catch {
      // Ignore bad pattern
    }
  }

  if (config.quoted) {
    patterns.push({
      regex:
        /(“[^”]{1,220}”|"[^"\n]{1,220}"|「[^」]{1,220}」|『[^』]{1,220}』)/g,
      color: "var(--hr-amber)",
      cls: "hr-text-color",
    });
  }
  if (config.bracketed) {
    patterns.push({
      regex:
        /(\([^)\n]{1,120}\)|\[[^\]\n]{1,120}\]|（[^）]{1,120}）|【[^】]{1,120}】)/g,
      color: "var(--hr-purple)",
      cls: "hr-text-color",
    });
  }
  if (config.number) {
    patterns.push({
      regex: /(\b\d+(?:[.,]\d+)?%?\b)/g,
      color: "var(--hr-accent)",
      cls: "hr-text-color",
    });
  }
  if (effectiveLatin) {
    patterns.push({
      regex: /(\b[A-Za-z][A-Za-z0-9'-]{1,}\b)/g,
      color: "var(--hr-green)",
      cls: "hr-text-color",
    });
  }
  if (config.punctuation) {
    patterns.push({
      regex: /([.,;:!?—–…、。，；：！？])/g,
      color: "var(--hr-text-muted)",
      cls: "hr-text-color",
    });
  }
  if (config.symbol) {
    patterns.push({
      regex: /([$€£¥%+=<>@#&*^~|\\/]+)/g,
      color: "var(--hr-red)",
      cls: "hr-text-color",
    });
  }

  if (patterns.length === 0) return;

  for (const pat of patterns) {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    let cur = walker.nextNode() as Text | null;
    while (cur) {
      if (
        !shouldSkipAidsElement(cur.parentElement, root) &&
        !cur.parentElement?.classList.contains("hr-text-color")
      ) {
        nodes.push(cur);
      }
      cur = walker.nextNode() as Text | null;
    }

    for (const node of nodes) {
      const text = node.nodeValue ?? "";
      pat.regex.lastIndex = 0;
      if (!pat.regex.test(text)) continue;
      pat.regex.lastIndex = 0;

      const frag = document.createDocumentFragment();
      let lastIdx = 0;
      let match: RegExpExecArray | null = pat.regex.exec(text);
      let guard = 0;
      while (match && guard < 400) {
        guard += 1;
        if (match[0].length === 0) {
          pat.regex.lastIndex += 1;
          match = pat.regex.exec(text);
          continue;
        }
        if (match.index > lastIdx) {
          frag.appendChild(
            document.createTextNode(text.slice(lastIdx, match.index)),
          );
        }
        const span = document.createElement("span");
        span.className = pat.cls;
        span.style.color = pat.color;
        span.textContent = match[0];
        frag.appendChild(span);
        lastIdx = match.index + match[0].length;
        match = pat.regex.exec(text);
      }
      if (lastIdx < text.length) {
        frag.appendChild(document.createTextNode(text.slice(lastIdx)));
      }
      node.parentNode?.replaceChild(frag, node);
    }
  }
}

/**
 * Stage 4: Bionic Reading.
 * - Bolds the leading fixation stem of non-CJK alphabetic words (>= 2 letters).
 * - Skips `<pre>`, `<code>`, `<ruby>`, `<svg>`, `<math>`, and `.hr-text-rule-*`.
 */
export function applyBionicReadingStage(
  root: HTMLElement,
  enabled: boolean,
): void {
  if (!enabled) return;

  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  let cur = walker.nextNode() as Text | null;
  while (cur) {
    if (
      !shouldSkipAidsElement(cur.parentElement, root) &&
      !cur.parentElement?.classList.contains("hr-bionic-bold")
    ) {
      const val = cur.nodeValue ?? "";
      if (/[A-Za-zÀ-ÖØ-öø-ÿ]{2,}/.test(val)) {
        nodes.push(cur);
      }
    }
    cur = walker.nextNode() as Text | null;
  }

  const wordRegex = /([A-Za-zÀ-ÖØ-öø-ÿ]{2,})/g;

  for (const node of nodes) {
    const text = node.nodeValue ?? "";
    wordRegex.lastIndex = 0;
    const frag = document.createDocumentFragment();
    let lastIdx = 0;
    let match: RegExpExecArray | null = wordRegex.exec(text);

    while (match) {
      if (match.index > lastIdx) {
        frag.appendChild(
          document.createTextNode(text.slice(lastIdx, match.index)),
        );
      }
      const word = match[0];
      const boldLen =
        word.length <= 3
          ? 1
          : word.length <= 6
            ? 2
            : Math.min(Math.ceil(word.length * 0.42), 6);

      const boldSpan = document.createElement("span");
      boldSpan.className = "hr-bionic-bold";
      boldSpan.textContent = word.slice(0, boldLen);
      frag.appendChild(boldSpan);

      const rest = word.slice(boldLen);
      if (rest.length > 0) {
        frag.appendChild(document.createTextNode(rest));
      }

      lastIdx = match.index + word.length;
      match = wordRegex.exec(text);
    }

    if (lastIdx < text.length) {
      frag.appendChild(document.createTextNode(text.slice(lastIdx)));
    }
    node.parentNode?.replaceChild(frag, node);
  }
}

/**
 * Full 5-stage Anti-Drift Pipeline coordinator:
 * 1. Revert prior visual wrappers cleanly
 * 2. Stage 1: OpenCC zh-convert (UTF-16 length-safe)
 * 3. Stage 2: textRules
 * 4. Stage 3: textColor
 * 5. Stage 4: bionic
 * 6. Stage 5: caller runs `applyHighlights()` LAST on stabilized TextNodes via `CSS.highlights`
 */
export function runReadingAidsPipeline(opts: {
  proseRoot: HTMLElement;
  bookId: string;
  zhConvert: ZhConvertMode;
  textRules: TextRule[];
  textColor: TextColorConfig;
  bionicReading: boolean;
  onApplyHighlightsStage: () => void;
}): void {
  const {
    proseRoot,
    bookId,
    zhConvert,
    textRules,
    textColor,
    bionicReading,
    onApplyHighlightsStage,
  } = opts;

  revertReadingAidsPipeline(proseRoot);
  applyZhConvertStage(proseRoot, zhConvert);
  applyTextRulesStage(proseRoot, textRules, bookId);
  applyTextColorStage(proseRoot, textColor);
  applyBionicReadingStage(proseRoot, bionicReading);
  onApplyHighlightsStage();
}

// ============================================================================
// RSVP Speed Reading Tokenizer + ORP Focal Index + Punctuation Multipliers
// ============================================================================

export interface RsvpToken {
  word: string;
  blockIndex: number;
  orpIndex: number;
  delayMultiplier: number;
  isSentenceStart: boolean;
}

export function computeOrpIndex(word: string): number {
  const cleanLen = Array.from(word.replace(/[^\p{L}\p{N}]/gu, "")).length;
  const len = cleanLen > 0 ? cleanLen : Array.from(word).length;
  if (len <= 3) return 0;
  if (len <= 6) return 1;
  if (len <= 9) return 2;
  if (len <= 13) return 3;
  return 4;
}

export function extractRsvpTokensFromProse(proseRoot: HTMLElement): {
  tokens: RsvpToken[];
  blocks: HTMLElement[];
} {
  const rawBlocks = Array.from(
    proseRoot.querySelectorAll<HTMLElement>(
      "p, h1, h2, h3, h4, h5, h6, li, blockquote, pre",
    ),
  ).filter((el) => (el.textContent ?? "").trim().length > 0);

  const blocks = rawBlocks.length > 0 ? rawBlocks : [proseRoot];
  const tokens: RsvpToken[] = [];

  type SegmenterCtor = new (
    locale: string,
    opts: { granularity: "word" },
  ) => {
    segment: (s: string) => Iterable<{ segment: string; isWordLike?: boolean }>;
  };

  const IntlSegmenter = (Intl as unknown as { Segmenter?: SegmenterCtor })
    .Segmenter;
  const cjkSegmenter = IntlSegmenter
    ? new IntlSegmenter("zh", { granularity: "word" })
    : null;

  blocks.forEach((block, blockIndex) => {
    const text = (block.textContent ?? "").replace(/\s+/g, " ").trim();
    if (!text) return;

    let isNextSentenceStart = true;
    const rawParts = text.split(" ");

    for (const part of rawParts) {
      if (!part) continue;
      if (
        cjkSegmenter &&
        /[\u3040-\u30ff\u4e00-\u9fff\u0e00-\u0e7f]/.test(part) &&
        part.length > 4
      ) {
        let buffer = "";
        for (const seg of cjkSegmenter.segment(part)) {
          const s = seg.segment;
          if (!s.trim()) continue;
          if (/^[.,!?;:，。！？；：、”’」』）】]+$/.test(s)) {
            buffer += s;
            if (buffer) {
              tokens.push(
                makeRsvpToken(buffer, blockIndex, isNextSentenceStart),
              );
              isNextSentenceStart = /[.!?。！？]$/.test(buffer);
              buffer = "";
            }
          } else {
            if (buffer) {
              tokens.push(
                makeRsvpToken(buffer, blockIndex, isNextSentenceStart),
              );
              isNextSentenceStart = /[.!?。！？]$/.test(buffer);
            }
            buffer = s;
          }
        }
        if (buffer) {
          tokens.push(makeRsvpToken(buffer, blockIndex, isNextSentenceStart));
          isNextSentenceStart = /[.!?。！？]$/.test(buffer);
        }
      } else {
        tokens.push(makeRsvpToken(part, blockIndex, isNextSentenceStart));
        isNextSentenceStart = /[.!?。！？]["”’»)]*$/.test(part);
      }
    }
  });

  return { tokens, blocks };
}

function makeRsvpToken(
  word: string,
  blockIndex: number,
  isSentenceStart: boolean,
): RsvpToken {
  let delayMultiplier = 1.0;
  if (/[.!?。！？]["”’»)]*$/.test(word)) {
    delayMultiplier = 2.0;
  } else if (/[,;:，；：、]["”’»)]*$/.test(word)) {
    delayMultiplier = 1.45;
  } else if (word.length >= 11) {
    delayMultiplier = 1.3;
  }
  return {
    word,
    blockIndex,
    orpIndex: computeOrpIndex(word),
    delayMultiplier,
    isSentenceStart,
  };
}

// ============================================================================
// Stepped Visual Line & Vertical-RL Column Clusterer for Reading Ruler
// ============================================================================

export interface VisualLineBand {
  top: number;
  bottom: number;
  height: number;
}

export interface VisualColumnBand {
  left: number;
  right: number;
  width: number;
}

export function collectVisibleVisualLines(
  proseRoot: HTMLElement,
  stageEl: HTMLElement,
): VisualLineBand[] {
  const stageRect = stageEl.getBoundingClientRect();
  const walker = document.createTreeWalker(proseRoot, NodeFilter.SHOW_TEXT);
  const rawBands: { top: number; bottom: number }[] = [];

  let cur = walker.nextNode() as Text | null;
  while (cur) {
    if ((cur.nodeValue ?? "").trim().length > 0) {
      const range = document.createRange();
      range.selectNodeContents(cur);
      const rects = range.getClientRects();
      for (let i = 0; i < rects.length; i++) {
        const r = rects[i];
        if (r.height < 4 || r.width < 2) continue;
        if (
          r.right < stageRect.left ||
          r.left > stageRect.right ||
          r.bottom < stageRect.top ||
          r.top > stageRect.bottom
        ) {
          continue;
        }
        rawBands.push({
          top: r.top - stageRect.top,
          bottom: r.bottom - stageRect.top,
        });
      }
    }
    cur = walker.nextNode() as Text | null;
  }

  rawBands.sort((a, b) => a.top - b.top);
  const lines: VisualLineBand[] = [];
  for (const b of rawBands) {
    const last = lines[lines.length - 1];
    if (last && b.top < last.bottom - 2) {
      last.top = Math.min(last.top, b.top);
      last.bottom = Math.max(last.bottom, b.bottom);
      last.height = last.bottom - last.top;
    } else {
      lines.push({ top: b.top, bottom: b.bottom, height: b.bottom - b.top });
    }
  }
  return lines;
}

/**
 * Collects vertical reading columns sorted right-to-left for `vertical-rl` mode.
 */
export function collectVisibleVisualColumns(
  proseRoot: HTMLElement,
  stageEl: HTMLElement,
): VisualColumnBand[] {
  const stageRect = stageEl.getBoundingClientRect();
  const walker = document.createTreeWalker(proseRoot, NodeFilter.SHOW_TEXT);
  const rawBands: { left: number; right: number }[] = [];

  let cur = walker.nextNode() as Text | null;
  while (cur) {
    if ((cur.nodeValue ?? "").trim().length > 0) {
      const range = document.createRange();
      range.selectNodeContents(cur);
      const rects = range.getClientRects();
      for (let i = 0; i < rects.length; i++) {
        const r = rects[i];
        if (r.width < 4 || r.height < 2) continue;
        if (
          r.right < stageRect.left ||
          r.left > stageRect.right ||
          r.bottom < stageRect.top ||
          r.top > stageRect.bottom
        ) {
          continue;
        }
        rawBands.push({
          left: r.left - stageRect.left,
          right: r.right - stageRect.left,
        });
      }
    }
    cur = walker.nextNode() as Text | null;
  }

  // Sort right-to-left for vertical-rl reading order
  rawBands.sort((a, b) => b.right - a.right);
  const cols: VisualColumnBand[] = [];
  for (const b of rawBands) {
    const last = cols[cols.length - 1];
    if (last && b.right > last.left + 2) {
      last.left = Math.min(last.left, b.left);
      last.right = Math.max(last.right, b.right);
      last.width = last.right - last.left;
    } else {
      cols.push({ left: b.left, right: b.right, width: b.right - b.left });
    }
  }
  return cols;
}
