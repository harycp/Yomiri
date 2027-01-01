/**
 * Hardened Footnote Detection & Safe DOM-Cloning Extraction Engine.
 *
 * Fixes key flaws from legacy engines:
 * 1. Walks up `.closest("a[href]")` first so clicking `<a epub:type="noteref"><sup>1</sup></a>` works!
 * 2. Checks semantic `epub:type`/`role` (`noteref`/`doc-noteref`) AND backlinks to prevent loops.
 * 3. Tightens Roman numeral regex so normal English words ("MIX", "CIVIL", "LID") are never misflagged.
 * 4. Never flags arbitrary linked `<img>` unless explicitly marked as footnote.
 * 5. Clones sibling DOM nodes (`cloneNode(true)`) instead of flattening to `textContent` so `<em>`/`<b>` survive,
 *    while stripping return backlinks (`↩`, `↑`).
 */

import { tr } from "./i18n";
import { type SectionInfo, getBookSection } from "./tauri";
import { resolveInternalLink } from "./readerEngine";

export interface ExtractedFootnote {
  label: string;
  html: string;
  plainText: string;
  targetSectionIndex: number;
  targetFragment: string | null;
  anchorRect: { left: number; top: number; bottom: number; width: number };
}

const FOOTNOTE_REF_ROLES = new Set(["noteref", "doc-noteref"]);
const FOOTNOTE_TARGET_ROLES = new Set([
  "footnote",
  "endnote",
  "rearnote",
  "note",
  "doc-footnote",
  "doc-endnote",
]);

function splitSemanticTokens(el: Element): string[] {
  const combined = `${el.getAttribute("epub:type") ?? ""} ${el.getAttribute("role") ?? ""}`;
  return combined
    .toLowerCase()
    .split(/[\s;]+/)
    .filter(Boolean);
}

export function isSemanticFootnoteRef(anchor: HTMLAnchorElement): boolean {
  const tokens = splitSemanticTokens(anchor);
  if (tokens.some((t) => FOOTNOTE_REF_ROLES.has(t))) return true;
  const cls = (anchor.getAttribute("class") ?? "").toLowerCase();
  return cls.includes("noteref") || cls.includes("footnote-ref");
}

function isSemanticFootnoteTarget(el: Element): boolean {
  const tokens = splitSemanticTokens(el);
  return tokens.some((t) => FOOTNOTE_TARGET_ROLES.has(t));
}

function isFootnoteBacklink(
  anchor: HTMLAnchorElement,
  docRoot: ParentNode,
): boolean {
  const href = anchor.getAttribute("href") ?? "";
  if (!href.startsWith("#") || href.length < 2) return false;
  const targetId = href.slice(1);
  const target = docRoot.querySelector(`[id="${CSS.escape(targetId)}"]`);
  if (!target) return false;
  if (
    target.tagName === "A" &&
    isSemanticFootnoteRef(target as HTMLAnchorElement)
  ) {
    return true;
  }
  const childA = target.querySelector("a");
  if (childA && isSemanticFootnoteRef(childA)) return true;
  const text = (anchor.textContent ?? "").trim();
  return /^[↩↑↶⏎]$/.test(text) || /back|return|kembali/i.test(text);
}

/**
 * Tightened heuristic footnote text detector (avoids false positives on English words).
 */
export function isHeuristicFootnoteAnchor(anchor: HTMLAnchorElement): boolean {
  const raw = (anchor.textContent ?? "").trim();
  if (!raw || raw.length > 10) return false;

  // Bracketed markers: [1], (a), 〔2〕, 【3】, {4}, [[1]]
  if (
    /^[\[\(\{〔【〈《〚]{1,2}[0-9a-zA-Z\u4e00-\u9fff]{1,4}[\]\)\}〕】〉》〛]{1,2}$/.test(
      raw,
    )
  ) {
    return true;
  }
  // Bare integer or circled number or footnote symbols
  if (/^\d{1,4}$/.test(raw)) return true;
  if (/^[\u2460-\u2473\u3251-\u325f\u32b1-\u32bf]$/.test(raw)) return true;
  if (/^[*†‡※§]+$/.test(raw)) return true;
  if (/^(fn|note|注|註)\d*$/i.test(raw)) return true;

  // Tightened Roman numerals ONLY inside <sup> or <= 3 chars
  const insideSup =
    anchor.closest("sup") !== null || anchor.querySelector("sup") !== null;
  if (
    (insideSup || raw.length <= 3) &&
    /^(?=[ivxlcdm])(x{0,3})(ix|iv|v?i{0,3})$/i.test(raw)
  ) {
    return true;
  }

  return false;
}

function findTargetElement(
  container: ParentNode,
  fragment: string,
): Element | null {
  try {
    const byId = container.querySelector(`[id="${CSS.escape(fragment)}"]`);
    if (byId) return byId;
    const byName = container.querySelector(`a[name="${CSS.escape(fragment)}"]`);
    if (byName) return byName;
  } catch {
    return null;
  }
  return null;
}

function stripBacklinksAndScripts(root: HTMLElement): void {
  root
    .querySelectorAll("script, style, iframe, object, embed, form")
    .forEach((el) => el.remove());

  // The popover is a read-only excerpt. Retain inline emphasis without
  // copying active controls, duplicate fragment targets or navigable links.
  root.querySelectorAll("[id],[name]").forEach((el) => {
    el.removeAttribute("id");
    el.removeAttribute("name");
  });
  root.querySelectorAll("a").forEach((a) => {
    const txt = (a.textContent ?? "").trim();
    if (/^[↩↑↶⏎]$/.test(txt) || a.getAttribute("role") === "doc-backlink") {
      a.remove();
    } else a.replaceWith(...Array.from(a.childNodes));
  });
}

function extractFootnoteHtmlFromTarget(target: Element): {
  html: string;
  plainText: string;
} | null {
  if ((target.textContent?.length ?? 0) > 3200) return null;
  const wrapper = document.createElement("div");

  // Case 1: Semantic <aside>, <li>, <div role="doc-footnote">
  if (
    isSemanticFootnoteTarget(target) ||
    target.tagName === "ASIDE" ||
    target.tagName === "LI"
  ) {
    wrapper.appendChild(target.cloneNode(true));
  } else if (
    target.tagName === "A" ||
    (target.textContent ?? "").trim().length <= 10
  ) {
    // Case 2: EPUB 2 flat `<a id="fn1">[1]</a> Footnote text... <a id="fn2">`
    let sib = target.nextSibling;
    let collected = false;
    let remaining = 3200,
      nodes = 0;
    while (sib) {
      if (
        sib.nodeType === Node.ELEMENT_NODE &&
        (sib as Element).tagName === target.tagName &&
        (sib as Element).hasAttribute("id")
      ) {
        break;
      }
      remaining -= sib.textContent?.length ?? 0;
      if (remaining < 0 || ++nodes > 256) return null;
      wrapper.appendChild(sib.cloneNode(true));
      collected = true;
      sib = sib.nextSibling;
    }

    // Case 3: `<p><a id="fn1">[1]</a> Footnote text</p>`
    const sibText = (wrapper.textContent ?? "").trim();
    if ((!collected || sibText.length <= 4) && target.parentElement) {
      const parent = target.parentElement;
      const tag = parent.tagName.toLowerCase();
      if (
        ["li", "p", "aside", "dd", "td", "div"].includes(tag) &&
        (parent.textContent?.length ?? 0) <= 3200
      ) {
        wrapper.innerHTML = "";
        wrapper.appendChild(parent.cloneNode(true));
      }
    }
  } else {
    wrapper.appendChild(target.cloneNode(true));
  }

  stripBacklinksAndScripts(wrapper);
  const plainText = (wrapper.textContent ?? "").replace(/\s+/g, " ").trim();
  if (plainText.length < 1 || plainText.length > 3200) {
    return null;
  }

  return {
    html: wrapper.innerHTML,
    plainText,
  };
}

/**
 * Attempts to resolve a clicked anchor inside `proseRoot` as an inline footnote popup.
 * Returns `null` if the link should be treated as a normal navigation jump.
 */
export async function tryExtractFootnote(
  clickedElement: Element,
  proseRoot: HTMLElement,
  bookId: string,
  currentSectionIndex: number,
  currentSectionHref: string,
  sections: SectionInfo[],
): Promise<ExtractedFootnote | null> {
  const anchor = clickedElement.closest("a[href]") as HTMLAnchorElement | null;
  if (!anchor || !proseRoot.contains(anchor)) return null;

  const href = anchor.getAttribute("href") ?? "";
  const resolved = resolveInternalLink(
    currentSectionIndex,
    currentSectionHref,
    href,
    sections,
  );
  if (!resolved || !resolved.fragment) return null;

  if (
    resolved.sectionIndex === currentSectionIndex &&
    isFootnoteBacklink(anchor, proseRoot)
  ) {
    return null;
  }

  const semanticRef = isSemanticFootnoteRef(anchor);
  const heuristicRef = isHeuristicFootnoteAnchor(anchor);

  let targetEl: Element | null = null;
  if (resolved.sectionIndex === currentSectionIndex) {
    targetEl = findTargetElement(proseRoot, resolved.fragment);
  } else if (semanticRef || heuristicRef) {
    // Load target chapter cleanly without navigating away
    try {
      const payload = await getBookSection(bookId, resolved.sectionIndex);
      const doc = new DOMParser().parseFromString(payload.html, "text/html");
      targetEl = findTargetElement(doc.body, resolved.fragment);
    } catch {
      return null;
    }
  }

  if (!targetEl) return null;

  const targetIsSemantic = isSemanticFootnoteTarget(targetEl);
  if (!semanticRef && !heuristicRef && !targetIsSemantic) {
    return null;
  }

  const extracted = extractFootnoteHtmlFromTarget(targetEl);
  if (!extracted) return null;

  const rect = anchor.getBoundingClientRect();
  return {
    label: (anchor.textContent ?? "").trim() || tr("Catatan Kaki"),
    html: extracted.html,
    plainText: extracted.plainText,
    targetSectionIndex: resolved.sectionIndex,
    targetFragment: resolved.fragment,
    anchorRect: {
      left: rect.left,
      top: rect.top,
      bottom: rect.bottom,
      width: rect.width,
    },
  };
}
