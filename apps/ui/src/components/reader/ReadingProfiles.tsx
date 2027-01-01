import { findPaperPreset } from "../../lib/readingAids";
import { useIsMobile } from "../../lib/useIsMobile";
import { useState } from "react";
import { tr, type Message } from "../../lib/i18n";
import {
  mergeStyle,
  captureProfile,
  snapshotProfile,
  readingProfiles,
  validProfileName,
  type ReaderOptions,
  type TapAction,
} from "../../lib/readerProfiles";
import type { ReaderTypography } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";

type Style = Partial<ReaderTypography>;
type Props = {
  value: ReaderTypography;
  format: string;
  applyBook: (style: Style) => Promise<boolean>;
};
const labels: Record<string, Message> = {
  novel: "Novel",
  study: "Akademik",
  language: "Belajar bahasa",
  night: "Malam hari",
  quick: "Membaca cepat",
};

export function ReadingProfiles({ value, format, applyBook }: Props) {
  const global = useYomiriStore((s) => s.settings.typography);
  const update = useYomiriStore((s) => s.updateTypography);
  const opts = global.reader_options ?? {};
  const [choice, setChoice] = useState("novel");
  const [scope, setScope] = useState("book");
  const [name, setName] = useState("");
  const [status, setStatus] = useState("");
  const [saving, setSaving] = useState(false);
  const profiles =
    opts.profiles &&
    typeof opts.profiles === "object" &&
    !Array.isArray(opts.profiles)
      ? opts.profiles
      : {};
  const custom = choice.startsWith("custom:");
  const key = choice.slice(7);
  const style = captureProfile(
    custom ? (profiles[key] ?? {}) : (readingProfiles[choice] ?? {}),
  );
  const preview = mergeStyle(value, style);
  const paper = findPaperPreset(preview.preset_theme);
  const currentOptions = () =>
    useYomiriStore.getState().settings.typography.reader_options ?? {};
  const saveOptions = (patch: ReaderOptions) =>
    update({ reader_options: { ...currentOptions(), ...patch } });
  async function persist(
    write: () => Promise<boolean>,
    message: Message,
    done?: () => void,
  ) {
    if (saving) return;
    setSaving(true);
    setStatus("");
    try {
      if (await write()) {
        done?.();
        setStatus(tr(message));
      } else setStatus(tr("Pilihan tampilan belum tersimpan."));
    } finally {
      setSaving(false);
    }
  }
  function apply() {
    void persist(() => {
      if (scope === "book") return applyBook(style);
      if (scope === "format")
        return saveOptions({
          formats: { ...currentOptions().formats, [format]: style },
        });
      return update(mergeStyle({ reader_options: currentOptions() }, style));
    }, "Profil diterapkan. Gaya khusus buku didahulukan.");
  }
  const trimmed = name.trim();
  return (
    <details className="hr-card-inset p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        {tr("Profil membaca")}
      </summary>
      <fieldset
        className="mt-3 min-w-0 space-y-2"
        disabled={saving}
        aria-busy={saving}
      >
        <select
          className="hr-select w-full"
          value={choice}
          aria-label={tr("Profil membaca")}
          onChange={(e) => {
            setChoice(e.target.value);
            setStatus("");
          }}
        >
          {Object.entries(labels).map(([id, label]) => (
            <option key={id} value={id}>
              {tr(label)}
            </option>
          ))}
          {Object.keys(profiles).map((id) => (
            <option key={id} value={"custom:" + id}>
              {id}
            </option>
          ))}
        </select>
        <p
          className="rounded-xl p-3"
          style={{
            fontFamily: preview.font_family,
            fontSize: preview.font_size_px,
            lineHeight: preview.line_height,
            letterSpacing: preview.letter_spacing_px,
            wordSpacing: preview.reader_options?.wordSpace,
            fontWeight: preview.bold_text ? 600 : 400,
            fontStyle: preview.italic_text ? "italic" : "normal",
            filter: "brightness(" + preview.brightness + ")",
            overflowWrap: "anywhere",
            backgroundColor:
              preview.custom_bg_hex || paper?.bg || "var(--hr-elevated)",
            color: preview.custom_fg_hex || paper?.fg || "var(--hr-text)",
          }}
        >
          {tr("Pagi itu, cahaya masuk melalui jendela perpustakaan.")}
        </p>
        <select
          className="hr-select w-full"
          value={scope}
          aria-label={tr("Terapkan pada")}
          onChange={(e) => setScope(e.target.value)}
        >
          <option value="book">{tr("Buku ini")}</option>
          <option value="format">{format.toUpperCase()}</option>
          <option value="all">{tr("Pengaturan global")}</option>
        </select>
        <div className="flex flex-wrap gap-1">
          <button className="hr-btn-primary-sm" onClick={apply}>
            {tr("Terapkan profil")}
          </button>
          {custom && (
            <button
              className="hr-btn-ghost"
              onClick={() => {
                const next = { ...profiles };
                delete next[key];
                void persist(
                  () => saveOptions({ profiles: next }),
                  "Profil dihapus.",
                  () => setChoice("novel"),
                );
              }}
            >
              {tr("Hapus profil")}
            </button>
          )}
          {opts.formats?.[format] && (
            <button
              className="hr-btn-ghost"
              onClick={() => {
                const next = { ...opts.formats };
                delete next[format];
                void persist(
                  () => saveOptions({ formats: next }),
                  "Gaya format direset.",
                );
              }}
            >
              {tr("Reset format")}
            </button>
          )}
        </div>
        <input
          className="hr-input w-full"
          aria-label={tr("Nama profil")}
          placeholder={tr("Nama profil")}
          maxLength={36}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <button
          className="hr-pill-btn"
          disabled={!validProfileName(trimmed, profiles)}
          onClick={() => {
            void persist(
              () =>
                saveOptions({
                  profiles: { ...profiles, [trimmed]: snapshotProfile(value) },
                }),
              "Profil tersimpan.",
              () => {
                setChoice("custom:" + trimmed);
                setName("");
              },
            );
          }}
        >
          {tr("Simpan tampilan saat ini")}
        </button>
        <p role="status">{status}</p>
      </fieldset>
    </details>
  );
}

const actions: [TapAction, Message][] = [
  ["next", "Halaman berikutnya"],
  ["previous", "Halaman sebelumnya"],
  ["controls", "Panel baca"],
  ["bookmark", "Tandai halaman"],
  ["off", "Mati"],
];
const zones = [
  ["left", "Ketuk kiri"],
  ["center", "Ketuk tengah"],
  ["right", "Ketuk kanan"],
  ["double", "Ketuk dua kali"],
] as const;
const toggles = [
  ["swipe", "Geser halaman"],
  ["brightnessSwipe", "Geser sisi kiri untuk kecerahan"],
  ["pinch", "Cubit untuk ukuran huruf"],
  ["chapters", "Geser dua jari untuk bab"],
  ["mouse", "Tombol samping tetikus"],
  ["touchpad", "Geser horizontal di touchpad"],
  ["reduced", "Kurangi animasi"],
] as const;

export function ReadingControls({
  value,
  patch,
  gestures,
}: {
  value: ReaderTypography;
  patch: (s: Style) => void;
  gestures: boolean;
}) {
  const opts = value.reader_options ?? {};
  const mobile = useIsMobile();
  const edge = opts.edge ?? (mobile ? 26 : 14);
  const save = (next: ReaderOptions) => patch({ reader_options: next });
  return (
    <details className="hr-card-inset p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        {gestures ? tr("Gestur dan navigasi") : tr("Kenyamanan membaca")}
      </summary>
      <div className="mt-3 space-y-3">
        {gestures ? (
          <>
            {zones.map(([key, title]) => (
              <label key={key} className="block">
                {tr(title)}
                <select
                  className="hr-select w-full"
                  value={opts[key] ?? ""}
                  onChange={(e) => save({ [key]: e.target.value || undefined })}
                >
                  <option value="">{tr("Sesuai perangkat")}</option>
                  {actions.map(([id, text]) => (
                    <option key={id} value={id}>
                      {tr(text)}
                    </option>
                  ))}
                </select>
              </label>
            ))}
            <label className="block">
              {tr("Lebar area tepi")} · {edge}%
              <input
                className="hr-range w-full"
                type="range"
                min="8"
                max="44"
                value={edge}
                onChange={(e) => save({ edge: Number(e.target.value) })}
              />
            </label>
            <div className="flex flex-wrap gap-1">
              <button
                className="hr-pill-btn"
                onClick={() =>
                  save({
                    left: "next",
                    right: "previous",
                    center: "controls",
                    edge: 40,
                  })
                }
              >
                {tr("Tangan kiri")}
              </button>
              <button
                className="hr-pill-btn"
                onClick={() =>
                  save({
                    right: "next",
                    left: "previous",
                    center: "controls",
                    edge: 40,
                  })
                }
              >
                {tr("Tangan kanan")}
              </button>
              <button
                className="hr-btn-ghost"
                onClick={() =>
                  save({
                    left: undefined,
                    right: undefined,
                    center: undefined,
                    edge: undefined,
                    double: undefined,
                  })
                }
              >
                {tr("Reset area")}
              </button>
            </div>
            {toggles.map(([key, label]) => (
              <label
                key={key}
                className="flex items-center justify-between gap-2"
              >
                {tr(label)}
                <input
                  type="checkbox"
                  checked={opts[key] ?? key === "swipe"}
                  onChange={(e) => save({ [key]: e.target.checked })}
                />
              </label>
            ))}
          </>
        ) : (
          <>
            <label className="flex items-center justify-between gap-2">
              {tr("Dua halaman otomatis saat mendatar")}
              <input
                type="checkbox"
                checked={opts.autoSpread ?? false}
                onChange={(e) => save({ autoSpread: e.target.checked })}
              />
            </label>
            <label className="block">
              {tr("Jarak kata")} · {opts.wordSpace ?? 0} px
              <input
                className="hr-range w-full"
                type="range"
                min="0"
                max="12"
                value={opts.wordSpace ?? 0}
                onChange={(e) => save({ wordSpace: Number(e.target.value) })}
              />
            </label>
            <label className="block">
              {tr("Lebar baca")} · {opts.measure ?? 860} px
              <input
                className="hr-range w-full"
                type="range"
                min="520"
                max="1160"
                step="20"
                value={opts.measure ?? 860}
                onChange={(e) => save({ measure: Number(e.target.value) })}
              />
            </label>
            <label className="flex justify-between">
              {tr("Pemenggalan kata")}
              <input
                type="checkbox"
                checked={opts.hyphens ?? true}
                onChange={(e) => save({ hyphens: e.target.checked })}
              />
            </label>
            <button
              className="hr-pill-btn"
              onClick={() =>
                patch({
                  preset_theme: "eink_day",
                  custom_bg_hex: "",
                  custom_fg_hex: "",
                  bold_text: true,
                  brightness: 1,
                })
              }
            >
              {tr("Kontras tinggi")}
            </button>
            <label className="flex justify-between">
              {tr("Jadwal kertas gelap")}
              <input
                type="checkbox"
                checked={!!opts.schedule}
                onChange={(e) => save({ schedule: e.target.checked })}
              />
            </label>
            {opts.schedule && (
              <div className="flex gap-2">
                {(["nightStart", "nightEnd"] as const).map((key, i) => (
                  <label key={key}>
                    {i ? tr("Hingga jam") : tr("Mulai jam")}
                    <select
                      className="hr-select w-full"
                      value={opts[key] ?? (i ? 6 : 20)}
                      onChange={(e) => save({ [key]: Number(e.target.value) })}
                    >
                      {Array.from({ length: 24 }, (_, h) => (
                        <option key={h} value={h}>
                          {String(h).padStart(2, "0")}.00
                        </option>
                      ))}
                    </select>
                  </label>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </details>
  );
}
