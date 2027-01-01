import type { SpeechOptions } from "../../lib/readAloudEngine";
import { tr, type Message } from "../../lib/i18n";
import { useState } from "react";
import {
  ChevronDown,
  Clock,
  ExternalLink,
  Pause,
  Play,
  RefreshCw,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Square,
  Volume2,
  X,
} from "lucide-react";
import {
  type FriendlyVoiceOption,
  type SleepTimerMode,
  hasIndonesianVoice,
} from "../../lib/speechController";
import { openOsSpeechSettings } from "../../lib/tauri";

interface ReadAloudBarProps {
  preferences: SpeechOptions;
  updatePreferences: (patch: SpeechOptions) => void;
  minutes: number;
  onBookmark: () => void;
  onSkip: (seconds: number) => void;
  playing: boolean;
  currentIndex: number;
  totalSegments: number;
  activeText: string;
  rate: number;
  voices: FriendlyVoiceOption[];
  selectedVoiceUri: string | null;
  sleepMode: SleepTimerMode;
  sleepRemainingSec: number | null;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onStop: () => void;
  onChangeRate: (rate: number) => void;
  onChangeVoice: (uri: string | null) => void;
  onRefreshVoices: () => Promise<void> | void;
  onChangeSleepMode: (mode: SleepTimerMode) => void;
  onStatus?: (msg: string) => void;
}

const RATE_OPTIONS = [0.75, 1, 1.25, 1.5, 1.75, 2];

const SLEEP_OPTIONS: { id: SleepTimerMode; label: Message }[] = [
  { id: "off", label: "Mati" },
  { id: "15", label: "15 mnt" },
  { id: "30", label: "30 mnt" },
  { id: "45", label: "45 mnt" },
  { id: "60", label: "60 mnt" },
  { id: "chapter", label: "Akhir bab" },
];

function formatCountdown(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function ReadAloudBar({
  playing,
  preferences,
  updatePreferences,
  minutes,
  onBookmark,
  onSkip,
  currentIndex,
  totalSegments,
  activeText,
  rate,
  voices,
  selectedVoiceUri,
  sleepMode,
  sleepRemainingSec,
  onTogglePlay,
  onPrev,
  onNext,
  onStop,
  onChangeRate,
  onChangeVoice,
  onRefreshVoices,
  onChangeSleepMode,
  onStatus,
}: ReadAloudBarProps) {
  const [rules, setRules] = useState(
    typeof preferences.pronunciation === "string"
      ? preferences.pronunciation
      : "",
  );
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const indonesianAvailable = hasIndonesianVoice(voices);
  const selectedVoice = selectedVoiceUri
    ? (voices.find((v) => v.uri === selectedVoiceUri) ?? null)
    : null;
  const activeVoiceBadge = selectedVoice
    ? selectedVoice.name
    : tr("Otomatis (sesuai bahasa buku)");

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefreshVoices();
      onStatus?.(tr("Daftar suara perangkat diperbarui."));
    } finally {
      setRefreshing(false);
    }
  };

  const handleOpenSettings = async () => {
    try {
      await openOsSpeechSettings();
      onStatus?.(
        tr(
          "Pengaturan Suara dibuka. Pilih Tambah suara → Bahasa Indonesia, lalu klik Muat Ulang.",
        ),
      );
    } catch (err) {
      onStatus?.(String(err));
    }
  };

  return (
    <div
      className="fixed bottom-[calc(3.5rem+env(safe-area-inset-bottom))] left-1/2 z-40 flex max-w-[calc(100vw-16px)] -translate-x-1/2 flex-col items-center gap-2"
      style={{
        maxHeight:
          "calc(100dvh - 4rem - env(safe-area-inset-top,0px) - env(safe-area-inset-bottom,0px))",
      }}
      onMouseDown={(e) => e.stopPropagation()}
    >
      {/* Compact Quiet Ivory Settings Popover */}
      {drawerOpen && (
        <div
          className="hr-popover min-h-0 overscroll-contain max-h-[min(68dvh,560px)] overflow-y-auto w-[380px] max-w-[calc(100vw-24px)] space-y-3 p-4 text-[12px]"
          style={{ color: "var(--hr-text)" }}
        >
          <div className="flex items-center justify-between">
            <span className="text-[13px] font-semibold">
              {tr("Pengaturan Baca Suara")}
            </span>
            <button
              type="button"
              onClick={() => setDrawerOpen(false)}
              className="hr-icon-btn"
              style={{ width: 28, height: 28 }}
              title={tr("Tutup")}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="hr-card-inset space-y-2 p-3">
            <p className="tabular-nums">
              {tr("Sekitar {0} menit tersisa di bagian ini", minutes)}
            </p>
            <div className="flex flex-wrap items-center gap-1">
              <button
                className="hr-pill-btn"
                aria-label={tr("Mundur sekitar 10 detik")}
                onClick={() => onSkip(-10)}
              >
                −10 s
              </button>
              <button
                className="hr-pill-btn"
                aria-label={tr("Maju sekitar 10 detik")}
                onClick={() => onSkip(10)}
              >
                +10 s
              </button>
              <button className="hr-pill-btn" onClick={onBookmark}>
                {tr("Simpan posisi dengar")}
              </button>
            </div>
            {(
              [
                ["pauses", "Jeda sesuai tanda baca"],
                ["skip", "Lewati nomor halaman dan tautan panjang"],
                ["unplug", "Jeda saat earphone dilepas"],
              ] as const
            ).map(
              ([key, label]) =>
                (key !== "unplug" || /android/i.test(navigator.userAgent)) && (
                  <label
                    className="flex items-center justify-between gap-2"
                    key={key}
                  >
                    {tr(label)}
                    <input
                      type="checkbox"
                      checked={preferences[key] !== false}
                      onChange={(e) =>
                        updatePreferences({ [key]: e.target.checked })
                      }
                    />
                  </label>
                ),
            )}
            <label className="block">
              {tr("Pengucapan khusus")}
              <textarea
                className="hr-input mt-1 w-full"
                rows={2}
                maxLength={1800}
                placeholder={tr("Satu per baris, misalnya Yomiri = Yo mi ri")}
                value={rules}
                onChange={(e) => setRules(e.target.value)}
              />
            </label>
            <button
              className="hr-pill-btn"
              disabled={rules === (preferences.pronunciation ?? "")}
              onClick={() => updatePreferences({ pronunciation: rules })}
            >
              {tr("Terapkan pengucapan")}
            </button>
          </div>
          {/* Voice selector with instant refresh */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Suara pembaca (")}
                {voices.length} {tr("tersedia)")}
              </span>
              <button
                type="button"
                onClick={() => void handleRefresh()}
                disabled={refreshing}
                className="hr-btn-ghost h-6 px-2 text-[11px]"
                title={tr("Perbarui daftar suara yang terpasang")}
              >
                <RefreshCw
                  className={`h-3 w-3 ${refreshing ? "animate-spin" : ""}`}
                />
                <span>{tr("Muat Ulang")}</span>
              </button>
            </div>
            <select
              value={selectedVoiceUri ?? ""}
              onChange={(e) => onChangeVoice(e.target.value || null)}
              className="hr-select h-8 w-full px-2.5 text-[12px]"
            >
              <option value="">{tr("Otomatis (sesuai bahasa buku)")}</option>
              {voices.map((v) => (
                <option key={v.uri} value={v.uri}>
                  {v.name} — {v.langLabel}
                </option>
              ))}
            </select>

            {!indonesianAvailable && /windows/i.test(navigator.userAgent) && (
              <div className="hr-card-inset mt-2 space-y-2 p-3 text-[11.5px]">
                <div className="font-medium">
                  {tr(
                    "Suara Bahasa Indonesia belum terpasang di perangkat ini",
                  )}
                </div>
                <p
                  className="leading-relaxed"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr(
                    "Anda dapat menambahkannya gratis lewat Pengaturan Suara Windows (",
                  )}
                  <strong>{tr("Tambah suara → Indonesia")}</strong>
                  {tr("), lalu klik")} <strong>{tr("Muat Ulang")}</strong>{" "}
                  {tr("tanpa perlu menutup aplikasi.")}
                </p>
                <div className="flex flex-wrap items-center gap-2 pt-0.5">
                  <button
                    type="button"
                    onClick={() => void handleOpenSettings()}
                    className="hr-btn-primary-sm h-7 px-3 text-[11px]"
                  >
                    <ExternalLink className="h-3 w-3" />
                    <span>{tr("Pasang Suara Indonesia")}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleRefresh()}
                    disabled={refreshing}
                    className="hr-btn-ghost h-7 px-2.5 text-[11px]"
                  >
                    <RefreshCw
                      className={`h-3 w-3 ${refreshing ? "animate-spin" : ""}`}
                    />
                    <span>{tr("Cek Ulang")}</span>
                  </button>
                </div>
              </div>
            )}
          </div>

          {/* Speed selector */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span
                className="text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Kecepatan baca")}
              </span>
              <span className="text-[11px] font-medium tabular-nums">
                {rate}×
              </span>
            </div>
            <div className="hr-segment w-full flex-wrap justify-between">
              {RATE_OPTIONS.map((r) => (
                <button
                  key={r}
                  type="button"
                  onClick={() => onChangeRate(r)}
                  className="hr-segment-btn flex-1 px-1.5 tabular-nums"
                  data-active={Math.abs(rate - r) < 0.01}
                >
                  {r}×
                </button>
              ))}
            </div>
          </div>

          {/* Sleep timer */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span
                className="flex items-center gap-1.5 text-[11px]"
                style={{ color: "var(--hr-text-muted)" }}
              >
                <Clock className="h-3.5 w-3.5" />
                <span>{tr("Waktu tidur")}</span>
              </span>
              {sleepMode === "chapter" ? (
                <span
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Berhenti di akhir bab")}
                </span>
              ) : sleepRemainingSec !== null ? (
                <span
                  className="text-[11px] tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Sisa")} {formatCountdown(sleepRemainingSec)}
                </span>
              ) : null}
            </div>
            <div className="flex flex-wrap gap-1.5">
              {SLEEP_OPTIONS.map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => onChangeSleepMode(opt.id)}
                  className="hr-pill-btn h-7 px-2.5 text-[11px]"
                  data-active={sleepMode === opt.id}
                >
                  {tr(opt.label)}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* Main Floating Quiet Ivory Player Pill */}
      <div
        className="hr-popover flex shrink-0 max-w-full items-center gap-1.5 rounded-full px-2.5 py-1.5 sm:gap-2 sm:px-3"
        style={{
          color: "var(--hr-text)",
          borderRadius: "999px",
        }}
      >
        <div
          className="hidden sm:flex h-7 w-7 shrink-0 items-center justify-center rounded-full"
          style={{
            backgroundColor: "var(--hr-surface)",
            color: "var(--hr-text-muted)",
          }}
        >
          <Volume2 className="h-3.5 w-3.5" />
        </div>

        <div className="hidden max-w-[190px] min-w-[105px] sm:block">
          <div className="truncate text-[12px] font-medium">
            {activeText || tr("Siap dibacakan")}
          </div>
          <div
            className="text-[10px] tabular-nums"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr("Kalimat")} {totalSegments > 0 ? currentIndex + 1 : 0} /{" "}
            {totalSegments}
            {" · "}
            {rate}×
            {sleepRemainingSec !== null
              ? ` · ${formatCountdown(sleepRemainingSec)}`
              : sleepMode === "chapter"
                ? tr(" · Akhir bab")
                : ""}
          </div>
        </div>

        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={onPrev}
            disabled={currentIndex <= 0}
            className="hr-icon-btn disabled:opacity-35"
            style={{ width: 30, height: 30 }}
            title={tr("Kalimat sebelumnya")}
          >
            <SkipBack className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={onTogglePlay}
            className="hr-btn-primary-sm px-3"
            style={{ height: 30 }}
            title={playing ? tr("Jeda") : tr("Putar")}
          >
            {playing ? (
              <Pause className="h-3.5 w-3.5" />
            ) : (
              <Play className="h-3.5 w-3.5" />
            )}
            <span>{playing ? tr("Jeda") : tr("Putar")}</span>
          </button>

          <button
            type="button"
            onClick={onNext}
            disabled={currentIndex >= totalSegments - 1}
            className="hr-icon-btn disabled:opacity-35"
            style={{ width: 30, height: 30 }}
            title={tr("Kalimat berikutnya")}
          >
            <SkipForward className="h-3.5 w-3.5" />
          </button>
        </div>

        <div
          className="h-4 w-px"
          style={{ backgroundColor: "var(--hr-border)" }}
        />

        {/* Directly visible Voice Picker trigger */}
        <button
          type="button"
          onClick={() => setDrawerOpen((v) => !v)}
          className="hr-btn-ghost h-7 min-w-0 max-w-[140px] gap-1 px-2 text-[11.5px] max-sm:!hidden"
          data-active={drawerOpen}
          title={tr("Pilih suara, kecepatan & waktu tidur")}
        >
          <span className="truncate">{activeVoiceBadge}</span>
          <ChevronDown className="h-3 w-3 shrink-0 opacity-70" />
        </button>

        <button
          type="button"
          onClick={() => setDrawerOpen((v) => !v)}
          className="hr-icon-btn"
          data-active={drawerOpen}
          style={{ width: 30, height: 30 }}
          title={tr("Kecepatan & waktu tidur")}
        >
          <SlidersHorizontal className="h-3.5 w-3.5" />
        </button>

        <button
          type="button"
          onClick={onStop}
          className="hr-icon-btn"
          style={{ width: 30, height: 30 }}
          title={tr("Berhenti")}
        >
          <Square className="h-3 w-3" />
        </button>
      </div>
    </div>
  );
}
