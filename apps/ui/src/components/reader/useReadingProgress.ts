import { useLayoutEffect, useMemo, type RefObject } from "react";
import { tr } from "../../lib/i18n";
import {
  buildLocationCfi,
  calculateByteWeightedProgress,
  findFirstVisibleBlock,
} from "../../lib/readerEngine";
import type { ReaderViewMode, SectionPayload } from "../../lib/tauri";
import { readingProgress, type OpenBookTab } from "../../store/useYomiriStore";
import type { PaperTurnSnapshot } from "./PaperTurnOverlay";

export interface TextPosition {
  section: number;
  page: number;
  xpath: string;
  snippet: string | null;
}

interface ProgressInputs {
  tab: OpenBookTab;
  currentPage: number;
  totalPages: number;
  totalUnits: number;
  scrollRatio: number;
  stride: number;
  viewMode: ReaderViewMode;
  isPaginated: boolean;
  isReflowable: boolean;
  isPdf: boolean;
  pdfPageCount: number | null;
  sectionPayload: SectionPayload | null;
  positionedSection: SectionPayload | null;
  loadingSection: boolean;
  sectionError: string | null;
  paperTurn: PaperTurnSnapshot | null;
  illustration: string | null;
  returnBanner: { sectionIndex: number } | null;
  peek: RefObject<{ sectionIndex: number } | null>;
  setTabSection: (bookId: string, section: number) => void;
  scrollerRef: RefObject<HTMLElement | null>;
  proseRef: RefObject<HTMLElement | null>;
  settledAnchor: RefObject<TextPosition | null>;
  restoredLayout: RefObject<{
    scroller: HTMLElement;
    top: number;
    anchor: TextPosition;
  } | null>;
}

/** Capture the primary viewport only after positioning. Section changes and
 * tab cleanup must measure the old DOM before React detaches it. */
export function useReadingProgress({
  tab,
  currentPage,
  totalPages,
  totalUnits,
  scrollRatio,
  stride,
  viewMode,
  isPaginated,
  isReflowable,
  isPdf,
  pdfPageCount,
  sectionPayload,
  positionedSection,
  loadingSection,
  sectionError,
  paperTurn,
  illustration,
  returnBanner,
  peek,
  setTabSection,
  scrollerRef,
  proseRef,
  settledAnchor,
  restoredLayout,
}: ProgressInputs) {
  const { session, currentSection, bookId, pendingJump } = tab;
  // A reader can turn a page and change the profile before the progress
  // debounce expires. Capture the new text locally once the slide has landed.
  useLayoutEffect(() => {
    if (
      !isPaginated ||
      !sectionPayload ||
      positionedSection !== sectionPayload ||
      loadingSection ||
      pendingJump ||
      returnBanner ||
      paperTurn
    )
      return;
    const deadline = performance.now() + 300;
    let frame = 0;
    const rememberPage = () => {
      const scroller = scrollerRef.current;
      const prose = proseRef.current;
      const last = settledAnchor.current;
      if (
        !scroller ||
        !prose ||
        (last?.section === currentSection && last.page === currentPage + 1)
      )
        return;
      if (Math.abs(Math.abs(scroller.scrollLeft) - currentPage * stride) >= 2) {
        if (performance.now() < deadline)
          frame = requestAnimationFrame(rememberPage);
        return;
      }
      const visible = findFirstVisibleBlock(scroller, prose, viewMode);
      if (visible) {
        restoredLayout.current = null;
        settledAnchor.current = {
          section: currentSection,
          page: currentPage + 1,
          xpath: visible.xpath,
          snippet: visible.snippet,
        };
      }
    };
    frame = requestAnimationFrame(rememberPage);
    return () => cancelAnimationFrame(frame);
  }, [
    currentSection,
    currentPage,
    isPaginated,
    loadingSection,
    stride,
    paperTurn,
    pendingJump,
    positionedSection,
    returnBanner,
    sectionPayload,
    viewMode,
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
    if (isPdf)
      return Number((((currentSection + 1) / totalUnits) * 100).toFixed(2));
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
  const readingReady =
    resumeReady &&
    (!isReflowable ||
      (!loadingSection &&
        !sectionError &&
        sectionPayload?.index === currentSection));
  useLayoutEffect(() => {
    // Only primary reader events feed this writer. Keep saving deliberate page
    // turns on desktop while the independent reference remains open.
    if (returnBanner || illustration || pendingJump || (isPdf && !pdfPageCount)) return;
    if (!readingReady || (isReflowable && paperTurn?.dragging)) return;

    const secInfo = session.sections[currentSection];
    const scroller = scrollerRef.current;
    const prose = proseRef.current;
    readingProgress.schedule(bookId, () => {
      let xpath: string | null = null;
      let cfi: string | null = null;
      let snippet: string | null = null;

      // During a slide the DOM may still show the preceding page.
      const expectedLeft = currentPage * stride;
      const settled =
        !isPaginated ||
        (scroller &&
          Math.abs(Math.abs(scroller.scrollLeft) - expectedLeft) < 2);
      if (isReflowable && scroller && prose && settled) {
        const held = restoredLayout.current;
        const samePosition =
          held &&
          held.scroller === scroller &&
          held.anchor.section === currentSection &&
          held.anchor.page === currentPage + 1 &&
          Math.abs(scroller.scrollTop - held.top) < 2;
        if (!samePosition) restoredLayout.current = null;
        const visible = samePosition
          ? held.anchor
          : findFirstVisibleBlock(scroller, prose, viewMode);
        if (visible) {
          xpath = visible.xpath;
          snippet = visible.snippet;
          settledAnchor.current = {
            section: currentSection,
            page: currentPage + 1,
            xpath,
            snippet,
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
    readingReady,
    isPdf,
    pdfPageCount,
    returnBanner,
    illustration,
    pendingJump,
    positionedSection,
    stride,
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
    viewMode,
  ]);

  return { computedProgressPct, resumeReady, readingReady };
}
