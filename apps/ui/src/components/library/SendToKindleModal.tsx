import { useState } from "react";
import { AlertTriangle, CheckCircle2, Mail, Send, X } from "lucide-react";
import {
  type Book,
  type SendToKindleMode,
  buildYomiriUrl,
  sendToKindle,
} from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import { EmptyCover } from "./EmptyCover";

interface SendToKindleModalProps {
  book: Book;
  protocolOrigin: string;
  onClose: () => void;
}

const MAX_KINDLE_BYTES = 50 * 1024 * 1024;

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function SendToKindleModal({
  book,
  protocolOrigin,
  onClose,
}: SendToKindleModalProps) {
  const settings = useYomiriStore((s) => s.settings);
  const authStatus = useYomiriStore((s) => s.authStatus);
  const syncConfigView = useYomiriStore((s) => s.syncConfigView);
  const updateSettings = useYomiriStore((s) => s.updateSettings);
  const setActiveNav = useYomiriStore((s) => s.setActiveNav);
  const setActiveTab = useYomiriStore((s) => s.setActiveTab);
  const setStatusMessage = useYomiriStore((s) => s.setStatusMessage);

  const hasPersonalSmtp = Boolean(
    syncConfigView?.config.smtp_email?.trim() &&
      syncConfigView?.has_smtp_password,
  );

  const [recipientEmail, setRecipientEmail] = useState(
    settings.kindle_email || "",
  );
  const [mode, setMode] = useState<SendToKindleMode>(
    authStatus?.authenticated
      ? "gateway"
      : hasPersonalSmtp
        ? "personal_smtp"
        : "gateway",
  );
  const [saveDefault, setSaveDefault] = useState(true);
  const [sending, setSending] = useState(false);
  const [feedback, setFeedback] = useState<{
    ok: boolean;
    message: string;
  } | null>(null);

  const overSizeLimit = book.file_size > MAX_KINDLE_BYTES;
  const coverUrl = book.cover_hash
    ? buildYomiriUrl(protocolOrigin, `cover/${book.id}?v=${book.cover_hash}`)
    : book.cover_url;

  const handleOpenSyncSetup = () => {
    onClose();
    setActiveTab("library");
    setActiveNav("sync");
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanEmail = recipientEmail.trim();
    if (!cleanEmail) {
      setFeedback({
        ok: false,
        message: "Masukkan alamat email @kindle.com tujuan.",
      });
      return;
    }
    setSending(true);
    setFeedback(null);
    try {
      const res = await sendToKindle(
        {
          book_id: book.id,
          recipient_email: cleanEmail,
          mode,
        },
        saveDefault,
      );
      if (saveDefault) {
        updateSettings({ kindle_email: res.recipient_email });
      }
      setFeedback({ ok: res.ok, message: res.message });
      setStatusMessage(res.message);
    } catch (err) {
      setFeedback({ ok: false, message: String(err) });
    } finally {
      setSending(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
      onClick={onClose}
    >
      <div
        className="hr-popover max-h-[90vh] w-full max-w-md overflow-y-auto"
        style={{ color: "var(--hr-text)" }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="flex items-center justify-between border-b px-5 py-4"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <div className="flex items-center gap-2 text-[15px] font-semibold">
            <Mail
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>Kirim ke Kindle</span>
          </div>
          <button
            type="button"
            disabled={sending}
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={(e) => void handleSend(e)} className="space-y-4 p-5">
          {/* Book Preview */}
          <div className="hr-card-inset flex items-center gap-3 rounded-xl p-3">
            <div className="hr-cover aspect-[2/3.05] w-11 shrink-0">
              {coverUrl ? (
                <img
                  src={coverUrl}
                  alt={book.title}
                  className="h-full w-full object-cover"
                />
              ) : (
                <EmptyCover
                  title={book.title}
                  author={book.author}
                  format={book.format}
                />
              )}
            </div>
            <div className="min-w-0 flex-1">
              <div className="truncate text-xs font-semibold">{book.title}</div>
              <div
                className="mt-0.5 truncate text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {book.author}
              </div>
              <div
                className="mt-1 text-[11px] tabular-nums uppercase"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {book.format} · {formatBytes(book.file_size)}
              </div>
            </div>
          </div>

          {overSizeLimit && (
            <div
              className="hr-card-inset flex items-start gap-2 rounded-xl p-3 text-xs"
              style={{ borderColor: "var(--hr-amber)" }}
            >
              <AlertTriangle
                className="mt-0.5 h-4 w-4 shrink-0"
                style={{ color: "var(--hr-amber)" }}
              />
              <span style={{ color: "var(--hr-amber)" }}>
                Ukuran buku melebihi batas lampiran 50 MB Amazon Send-to-Kindle.
              </span>
            </div>
          )}

          {/* Recipient */}
          <label className="block space-y-1 text-xs">
            <span style={{ color: "var(--hr-text-muted)" }}>
              Alamat Email Kindle Tujuan
            </span>
            <input
              type="email"
              required
              value={recipientEmail}
              onChange={(e) => setRecipientEmail(e.target.value)}
              placeholder="nama_anda@kindle.com"
              className="hr-input h-9 w-full px-3 text-xs"
            />
          </label>

          <div className="flex items-center justify-between gap-3 text-xs">
            <span>Simpan sebagai alamat Kindle bawaan</span>
            <button
              type="button"
              role="switch"
              aria-checked={saveDefault}
              aria-label="Simpan sebagai alamat Kindle bawaan"
              onClick={() => setSaveDefault((v) => !v)}
              className="hr-switch"
            >
              <span className="hr-switch-thumb" />
            </button>
          </div>

          {/* Delivery Mode */}
          <div className="space-y-2">
            <div
              className="text-xs font-medium"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Jalur Pengiriman
            </div>
            <div className="hr-segment-full">
              <button
                type="button"
                onClick={() => setMode("gateway")}
                className="hr-segment-btn"
                data-active={mode === "gateway"}
              >
                Yomiri Cloud
              </button>
              <button
                type="button"
                onClick={() => setMode("personal_smtp")}
                className="hr-segment-btn"
                data-active={mode === "personal_smtp"}
              >
                Email Pribadi
              </button>
            </div>

            {mode === "gateway" && !authStatus?.authenticated && (
              <div
                className="hr-card-inset flex items-center justify-between gap-2 rounded-xl px-3 py-2.5 text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>Masuk ke akun Yomiri Cloud untuk mengirim.</span>
                <button
                  type="button"
                  onClick={handleOpenSyncSetup}
                  className="shrink-0 font-semibold hover:underline"
                  style={{ color: "var(--hr-text)" }}
                >
                  Buka Akun
                </button>
              </div>
            )}

            {mode === "personal_smtp" && !hasPersonalSmtp && (
              <div
                className="hr-card-inset flex items-center justify-between gap-2 rounded-xl px-3 py-2.5 text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <span>Email pengirim pribadi belum diatur.</span>
                <button
                  type="button"
                  onClick={handleOpenSyncSetup}
                  className="shrink-0 font-semibold hover:underline"
                  style={{ color: "var(--hr-text)" }}
                >
                  Atur Email
                </button>
              </div>
            )}
          </div>

          {feedback && (
            <div
              className="hr-card-inset flex items-start gap-2 rounded-xl p-3 text-xs"
              style={{
                borderColor: feedback.ok
                  ? "var(--hr-green)"
                  : "var(--hr-red)",
                color: feedback.ok ? "var(--hr-green)" : "var(--hr-red)",
              }}
            >
              {feedback.ok ? (
                <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
              ) : (
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
              )}
              <span>{feedback.message}</span>
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              disabled={sending}
              onClick={onClose}
              className="hr-btn-ghost"
            >
              Tutup
            </button>
            <button
              type="submit"
              disabled={sending || overSizeLimit}
              className="hr-btn-primary-sm disabled:opacity-50"
            >
              <Send className="h-3.5 w-3.5" />
              <span>{sending ? "Mengirim…" : "Kirim ke Kindle"}</span>
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
