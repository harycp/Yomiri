import { tr } from "../../lib/i18n";
import { useEffect, useState } from "react";
import { Delete } from "lucide-react";
import { type AppLockMode, verifyAppLockSecret } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import { BrandMark } from "../brand/BrandMark";

interface AppLockOverlayProps {
  mode: AppLockMode;
  onUnlocked: () => void;
}

export function AppLockOverlay({ mode, onUnlocked }: AppLockOverlayProps) {
  const theme = useYomiriStore((s) => s.theme);
  const [input, setInput] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [failedCount, setFailedCount] = useState(0);
  const [cooldownSec, setCooldownSec] = useState(0);

  useEffect(() => {
    if (cooldownSec <= 0) return;
    const t = window.setInterval(() => {
      setCooldownSec((c) => Math.max(0, c - 1));
    }, 1000);
    return () => window.clearInterval(t);
  }, [cooldownSec]);

  // Suppress global app shortcuts while locked
  useEffect(() => {
    const block = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) {
        e.stopPropagation();
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", block, true);
    return () => window.removeEventListener("keydown", block, true);
  }, []);

  const submit = async (val: string) => {
    if (checking || cooldownSec > 0 || !val.trim()) return;
    setChecking(true);
    setError(null);
    try {
      const ok = await verifyAppLockSecret(val);
      if (ok) {
        setInput("");
        setFailedCount(0);
        onUnlocked();
      } else {
        const nextFails = failedCount + 1;
        setFailedCount(nextFails);
        setInput("");
        if (nextFails >= 5) {
          const wait = Math.min(60, (nextFails - 4) * 10);
          setCooldownSec(wait);
          setError(
            tr("Terlalu banyak percobaan salah. Tunggu {0} detik.", wait),
          );
        } else {
          setError(
            mode === "pin"
              ? tr("PIN tidak cocok. Coba lagi.")
              : tr("Kata sandi tidak cocok. Coba lagi."),
          );
        }
      }
    } catch {
      setInput("");
      setError(tr("Kunci aplikasi tidak dapat dibaca. Coba lagi."));
    } finally {
      setChecking(false);
    }
  };

  return (
    <div
      className="hr-safe-top hr-safe-bottom hr-safe-x fixed inset-0 z-[100] flex items-center justify-center overflow-y-auto p-4 sm:p-6"
      style={{ backgroundColor: "var(--hr-bg)", color: "var(--hr-text)" }}
    >
      <div className="hr-card flex w-full max-w-sm flex-col items-center rounded-2xl p-7 text-center">
        <BrandMark theme={theme} size={56} className="mb-3" />

        <div
          className="mb-1 text-[22px] italic"
          style={{
            fontFamily:
              '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
            letterSpacing: "-0.02em",
          }}
        >
          Yomiri
        </div>
        <p
          className="mb-5 text-[13px]"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {mode === "pin"
            ? tr("Masukkan PIN untuk membuka perpustakaan")
            : tr("Masukkan kata sandi untuk membuka perpustakaan")}
        </p>

        {mode === "pin" ? (
          <div className="w-full space-y-4">
            {/* PIN dots */}
            <div className="flex justify-center gap-2.5 py-1">
              {Array.from(
                { length: Math.max(4, Math.min(8, input.length || 4)) },
                (_, i) => (
                  <span
                    key={i}
                    className="h-3 w-3 rounded-full transition-colors"
                    style={{
                      backgroundColor:
                        i < input.length
                          ? "var(--hr-text)"
                          : "var(--hr-border)",
                    }}
                  />
                ),
              )}
            </div>

            <form
              onSubmit={(e) => {
                e.preventDefault();
                void submit(input);
              }}
              className="space-y-3"
            >
              <input
                type="password"
                inputMode="numeric"
                autoFocus
                disabled={cooldownSec > 0 || checking}
                value={input}
                onChange={(e) =>
                  setInput(e.target.value.replace(/\D/g, "").slice(0, 8))
                }
                placeholder={tr("4–8 angka")}
                className="hr-input h-10 w-full px-3 text-center text-[15px] tracking-widest tabular-nums"
              />

              {/* Compact Keypad */}
              <div className="grid grid-cols-3 gap-2">
                {["1", "2", "3", "4", "5", "6", "7", "8", "9"].map((digit) => (
                  <button
                    key={digit}
                    type="button"
                    disabled={cooldownSec > 0 || checking}
                    onClick={() =>
                      setInput((prev) =>
                        prev.length < 8 ? prev + digit : prev,
                      )
                    }
                    className="hr-card-inset h-10 text-[15px] font-medium tabular-nums transition-colors hover:bg-[var(--hr-hover)]"
                  >
                    {digit}
                  </button>
                ))}
                <button
                  type="button"
                  disabled={cooldownSec > 0 || checking}
                  onClick={() => setInput("")}
                  className="hr-card-inset h-10 text-[12px] transition-colors hover:bg-[var(--hr-hover)]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Hapus")}
                </button>
                <button
                  type="button"
                  disabled={cooldownSec > 0 || checking}
                  onClick={() =>
                    setInput((prev) => (prev.length < 8 ? `${prev}0` : prev))
                  }
                  className="hr-card-inset h-10 text-[15px] font-medium tabular-nums transition-colors hover:bg-[var(--hr-hover)]"
                >
                  0
                </button>
                <button
                  type="button"
                  disabled={cooldownSec > 0 || checking}
                  onClick={() => setInput((prev) => prev.slice(0, -1))}
                  className="hr-card-inset flex h-10 items-center justify-center transition-colors hover:bg-[var(--hr-hover)]"
                  style={{ color: "var(--hr-text-muted)" }}
                  title={tr("Hapus satu angka")}
                >
                  <Delete className="h-4 w-4" />
                </button>
              </div>

              <button
                type="submit"
                disabled={checking || cooldownSec > 0 || input.length < 4}
                className="hr-btn-primary w-full justify-center disabled:opacity-45"
              >
                {checking
                  ? tr("Memeriksa…")
                  : cooldownSec > 0
                    ? tr("Tunggu {0} dtk", cooldownSec)
                    : tr("Buka Kunci")}
              </button>
            </form>
          </div>
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void submit(input);
            }}
            className="w-full space-y-3"
          >
            <input
              type="password"
              autoFocus
              disabled={cooldownSec > 0 || checking}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder={tr("Kata sandi…")}
              className="hr-input h-10 w-full px-3.5 text-[13px]"
            />
            <button
              type="submit"
              disabled={checking || cooldownSec > 0 || !input.trim()}
              className="hr-btn-primary w-full justify-center disabled:opacity-45"
            >
              {checking
                ? tr("Memeriksa…")
                : cooldownSec > 0
                  ? tr("Tunggu {0} dtk", cooldownSec)
                  : tr("Buka Kunci")}
            </button>
          </form>
        )}

        {error && (
          <p className="mt-3 text-[12px]" style={{ color: "var(--hr-red)" }}>
            {error}
          </p>
        )}
      </div>
    </div>
  );
}
