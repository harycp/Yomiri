import { useState, useEffect, type ReactNode } from "react";
import { BrandMark } from "../brand/BrandMark";
import { AppLockOverlay } from "./AppLockOverlay";
import { tr } from "../../lib/i18n";
import { getAppLockStatus, type AppLockStatus } from "../../lib/tauri";

type StartupAccess =
  | { phase: "checking" | "failed" }
  | {
      phase: "disabled" | "manual" | "locked" | "verified";
      status: AppLockStatus;
    };

function startupAccess(status: AppLockStatus): StartupAccess {
  if (
    typeof status?.enabled !== "boolean" ||
    status.has_secret !== status.enabled ||
    typeof status.lock_on_startup !== "boolean" ||
    !["pin", "password"].includes(status.mode) ||
    !Number.isSafeInteger(status.idle_timeout_minutes) ||
    status.idle_timeout_minutes < 0
  )
    return { phase: "failed" };
  if (!status.enabled) return { phase: "disabled", status };
  return { phase: status.lock_on_startup ? "locked" : "manual", status };
}

// Keep the entire library (including its effects and splash timer) unmounted
// until the host confirms access for this launch.
export function StartupAccessGate({
  children,
}: {
  children: (status: AppLockStatus) => ReactNode;
}) {
  const [access, setAccess] = useState<StartupAccess>({ phase: "checking" });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    const finish = (next: StartupAccess) => {
      if (!active) return;
      active = false;
      window.clearTimeout(timeout);
      setAccess(next);
    };
    const timeout = window.setTimeout(() => finish({ phase: "failed" }), 10000);
    void getAppLockStatus()
      .then((status) => finish(startupAccess(status)))
      .catch(() => finish({ phase: "failed" }));
    return () => {
      active = false;
      window.clearTimeout(timeout);
    };
  }, [attempt]);

  if (!("status" in access)) {
    return (
      <main
        className="hr-safe-top hr-safe-bottom flex h-full flex-col items-center justify-center gap-4 p-6 text-center"
        style={{ backgroundColor: "var(--hr-bg)", color: "var(--hr-text)" }}
      >
        <BrandMark theme="obsidian_dark" size={56} />
        {access.phase === "failed" ? (
          <>
            <p role="alert">
              {tr(
                "Kunci aplikasi belum bisa diperiksa. Perpustakaan tetap terkunci.",
              )}
            </p>
            <button
              className="hr-btn hr-btn-primary"
              onClick={() => {
                setAccess({ phase: "checking" });
                setAttempt((value) => value + 1);
              }}
            >
              {tr("Coba lagi")}
            </button>
          </>
        ) : (
          <p role="status">{tr("Memeriksa kunci aplikasi…")}</p>
        )}
      </main>
    );
  }
  if (access.phase === "locked") {
    return (
      <AppLockOverlay
        mode={access.status.mode}
        onUnlocked={() =>
          setAccess({ phase: "verified", status: access.status })
        }
      />
    );
  }
  return children(access.status);
}
