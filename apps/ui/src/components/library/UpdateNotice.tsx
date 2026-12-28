import { useEffect } from "react";
import { X } from "lucide-react";
import { tr } from "../../lib/i18n";
import { initializeUpdates, useUpdates } from "../../store/useUpdates";
import { useYomiriStore } from "../../store/useYomiriStore";

export function UpdateNotice() {
  const { whatsNew, phase, later, result, percent, message } = useUpdates();
  const activeNav = useYomiriStore((s) => s.activeNav);
  const activeTab = useYomiriStore((s) => s.activeTabId);
  useEffect(() => {
    void initializeUpdates();
  }, []);
  if (phase === "installing")
    return (
      <div
        role="status"
        className="fixed inset-0 z-50 grid place-items-center bg-[var(--hr-bg)] p-6 text-sm"
      >
        {tr("Menyimpan sesi dan membuat titik pemulihan…")}
      </div>
    );
  if (whatsNew)
    return (
      <section className="hr-card mx-2 mt-1 flex items-start justify-between gap-3 rounded-xl px-4 py-2 text-xs">
        <details>
          <summary className="cursor-pointer py-1">
            {tr("Pembaruan berhasil")} · {tr("Yang baru")}
          </summary>
          <p className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap break-words leading-relaxed">
            {whatsNew}
          </p>
        </details>
        <button
          aria-label={tr("Tutup")}
          className="hr-icon-btn"
          onClick={() => useUpdates.setState({ whatsNew: "" })}
        >
          <X size={14} />
        </button>
      </section>
    );
  if (
    later ||
    (activeNav === "settings" && activeTab === "library") ||
    !result?.has_update
  )
    return null;
  const label =
    phase === "downloading"
      ? tr("Mengunduh…") + " " + percent + "%"
      : phase === "ready"
        ? tr("Pembaruan siap dipasang")
        : message || tr("Versi {0} tersedia", result.latest_version);
  function show() {
    useYomiriStore.getState().setActiveNav("settings");
    const section = () => document.getElementById("app-updates");
    if (section()) {
      section()?.scrollIntoView();
      return;
    }
    const observer = new MutationObserver(() => {
      if (section()) {
        section()?.scrollIntoView();
        observer.disconnect();
      }
    });
    observer.observe(document.body, { subtree: true, childList: true });
    window.setTimeout(() => observer.disconnect(), 3000);
  }
  return (
    <div className="flex shrink-0 items-center justify-center gap-2 bg-[var(--hr-surface)] px-3 text-xs">
      <button
        className="min-w-0 truncate py-2 font-medium tabular-nums"
        onClick={show}
      >
        {label}
      </button>
      <button
        className="hr-icon-btn"
        aria-label={tr("Nanti saja")}
        onClick={() => useUpdates.setState({ later: true })}
      >
        <X size={14} />
      </button>
    </div>
  );
}
