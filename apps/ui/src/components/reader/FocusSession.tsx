import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Timer, X } from "lucide-react";
import { tr } from "../../lib/i18n";
import {
  focusMarks,
  focusSeconds,
  summarizeFocus,
  type FocusRun,
} from "../../lib/focusSession";
import {
  flushReadingActivity,
  formatDurationCompact,
  formatLocalYmd,
} from "../../lib/readingTracker";
import { type Note, getReadingGoals } from "../../lib/tauri";
import { type OpenBookTab, useYomiriStore } from "../../store/useYomiriStore";

function clock(seconds: number) {
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
}

export function useFocusSession(
  tab: OpenBookTab,
  active: number,
  notes: Note[],
  ready: boolean,
) {
  const [run, setRun] = useState<FocusRun | null>(() => tab.focus ?? null);
  useEffect(()=>{
    if (!ready || !tab.focusMinutes) return;
    if (!run) setRun({target:tab.focusMinutes*60,elapsed:0,baseline:active,pages:0,hidden:false,...focusMarks(notes)});
    useYomiriStore.setState(s=>({openTabs:s.openTabs.map(t=>t.bookId===tab.bookId?{...t,focusMinutes:undefined}:t)}));
  },[ready,tab.focusMinutes,tab.bookId,notes,active,run]);
  const [panel, toggle] = useState(false);
  const [minutes, setMinutes] = useState(25);
  const [custom, setCustom] = useState(false);
  const [hidden, hide] = useState(false);
  const [summary, setSummary] = useState<ReturnType<
    typeof summarizeFocus
  > | null>(null);
  const [dailyMet, met] = useState(false);
  const daily = useYomiriStore((s) => s.settings.daily_goal_minutes);
  const latest = useRef({ run, active });
  useLayoutEffect(() => {
    latest.current = { run, active };
  }, [run, active]);
  // Retain the active timer in memory only while its book tab remains open.
  useLayoutEffect(
    () => () => {
      const { run, active } = latest.current;
      if (
        !run &&
        !useYomiriStore
          .getState()
          .openTabs.some((t) => t.bookId === tab.bookId && t.focus)
      )
        return;
      const focus = run
        ? { ...run, elapsed: focusSeconds(run, active), baseline: 0 }
        : undefined;
      useYomiriStore.setState((s) => ({
        openTabs: s.openTabs.map((t) =>
          t.bookId === tab.bookId ? { ...t, focus } : t,
        ),
      }));
    },
    [tab.bookId],
  );
  const elapsed = run ? focusSeconds(run, active) : 0;
  function finish() {
    if (!run) return;
    setSummary(summarizeFocus(run, active, notes));
    setRun(null);
    toggle(false);
  }
  useEffect(() => {
    if (run && run.target > 0 && elapsed >= run.target && !panel) finish();
  }, [run, elapsed, panel]);
  useEffect(() => {
    let live = true;
    if (summary && daily > 0) {
      void flushReadingActivity()
        .then(() => getReadingGoals(formatLocalYmd()))
        .then((s) => {
          if (live) met(s.today_seconds >= daily * 60);
        })
        .catch(() => {});
    }
    return () => {
      live = false;
    };
  }, [summary, daily]);
  function resume() {
    if (run) setRun({ ...run, elapsed, baseline: active });
    toggle(false);
  }
  useEffect(() => {
    if (!panel) return;
    const back = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      e.stopImmediatePropagation();
      if (e.type === "popstate")
        window.history.pushState({ yomiriBack: true }, "");
      resume();
    };
    window.addEventListener("keydown", back, true);
    window.addEventListener("popstate", back, true);
    return () => {
      window.removeEventListener("keydown", back, true);
      window.removeEventListener("popstate", back, true);
    };
  }, [panel, run, active]);
  const button = (
    <button
      type="button"
      className={run ? "hr-pill-btn tabular-nums" : "hr-icon-btn shrink-0"}
      title={run ? tr("Jeda sesi fokus") : tr("Sesi fokus")}
      aria-label={run ? tr("Jeda sesi fokus") : tr("Sesi fokus")}
      disabled={!ready && !run}
      onClick={() => {
        setSummary(null);
        toggle(true);
      }}
    >
      <Timer size={17} />
      {run && clock(run.target ? run.target - elapsed : elapsed)}
    </button>
  );
  const overlay = (
    <>
      {panel && (
        <div
          className="absolute inset-0 z-50 flex items-center justify-center bg-[var(--hr-selected)] p-3"
          onClick={(e) => {
            if (e.currentTarget === e.target) resume();
          }}
        >
          <section
            className="hr-popover max-h-full w-full max-w-sm space-y-4 overflow-y-auto rounded-2xl p-5 text-sm"
            role="dialog"
            aria-modal="true"
            aria-label={tr("Sesi fokus")}
            onKeyDown={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between">
              <h2 className="font-semibold">
                {run ? tr("Fokus dijeda") : tr("Sesi fokus")}
              </h2>
              <button
                className="hr-icon-btn"
                autoFocus
                title={tr("Tutup")}
                onClick={resume}
              >
                <X size={16} />
              </button>
            </div>
            {run ? (
              <>
                <p className="text-3xl tabular-nums">
                  {clock(elapsed)} {run.target > 0 && " / " + clock(run.target)}
                </p>
                <div className="flex flex-wrap gap-2">
                  <button className="hr-btn-primary" onClick={resume}>
                    {tr("Lanjutkan sesi")}
                  </button>
                  <button className="hr-btn" onClick={finish}>
                    {tr("Akhiri sesi")}
                  </button>
                </div>
              </>
            ) : (
              <form
                className="space-y-4"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (!ready) return;
                  met(false);
                  setSummary(null);
                  setRun({
                    target: minutes * 60,
                    baseline: active,
                    elapsed: 0,
                    pages: 0,
                    hidden,
                    ...focusMarks(notes),
                  });
                  toggle(false);
                }}
              >
                <div className="flex flex-wrap gap-2">
                  {[5, 15, 25, 30, 60, 0].map((n) => (
                    <button
                      key={n}
                      type="button"
                      className="hr-pill-btn"
                      data-active={!custom && minutes === n}
                      aria-pressed={!custom && minutes === n}
                      onClick={() => {
                        setMinutes(n);
                        setCustom(false);
                      }}
                    >
                      {n ? n + " " + tr("mnt") : tr("Tanpa batas")}
                    </button>
                  ))}
                  <button
                    type="button"
                    className="hr-pill-btn"
                    data-active={custom}
                    aria-pressed={custom}
                    onClick={() => {
                      setCustom(true);
                      setMinutes(10);
                    }}
                  >
                    {tr("Durasi khusus")}
                  </button>
                </div>
                {custom && (
                  <label>
                    {tr("Menit")}{" "}
                    <input
                      className="hr-input h-10 w-24 px-3"
                      type="number"
                      min={1}
                      max={1440}
                      required
                      value={minutes || ""}
                      onChange={(e) => setMinutes(Number(e.target.value))}
                    />
                  </label>
                )}
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    style={{ accentColor: "var(--hr-accent)" }}
                    checked={hidden}
                    onChange={(e) => hide(e.target.checked)}
                  />
                  {tr("Sembunyikan bilah baca")}
                </label>
                <p className="text-xs text-[var(--hr-text-muted)]">
                  {tr(
                    "Hanya waktu baca aktif yang dihitung. Ketuk pengatur waktu untuk menjeda.",
                  )}
                </p>
                <button
                  type="submit"
                  disabled={!ready}
                  className="hr-btn-primary w-full"
                >
                  {tr("Mulai fokus")}
                </button>
              </form>
            )}
          </section>
        </div>
      )}
      {summary && (
        <section
          role="status"
          className="hr-popover hr-safe-bottom absolute bottom-3 left-1/2 z-30 max-h-[85%] w-max max-w-[94%] -translate-x-1/2 space-y-2 overflow-y-auto rounded-2xl p-4 text-sm"
        >
          <h2 className="font-semibold">
            {summary.completed
              ? tr("Target fokus tercapai")
              : tr("Ringkasan fokus")}{" "}
            · {formatDurationCompact(summary.seconds)}
          </h2>
          <p className="text-xs tabular-nums">
            {tr("Halaman maju")} {summary.pages} · {tr("Sorotan")}{" "}
            {summary.highlights} · {tr("Catatan")} {summary.notes}
          </p>
          {dailyMet && (
            <p className="text-xs">{tr("Target harian tercapai")}</p>
          )}
          <div className="flex flex-wrap gap-2">
            <button
              className="hr-btn-primary-sm"
              onClick={() => setSummary(null)}
            >
              {tr("Kembali membaca")}
            </button>
            <button
              className="hr-btn-ghost"
              onClick={() => useYomiriStore.getState().setActiveTab("library")}
            >
              {tr("Pustaka")}
            </button>
          </div>
        </section>
      )}
    </>
  );
  return {
    panel,
    button,
    overlay,
    hidden: run?.hidden,
    active: !!run,
    advance: () =>
      setRun((r) => (r && !panel ? { ...r, pages: r.pages + 1 } : r)),
  };
}
