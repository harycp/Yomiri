import { useEffect, useState, type FormEvent } from "react";
import { Check, Target } from "lucide-react";
import { tr, countLabel, appLocale } from "../../lib/i18n";
import { formatDurationCompact as duration } from "../../lib/readingTracker";
import {
  getReadingGoals,
  saveReadingGoals,
  type GoalStatus,
} from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";

export function ReadingGoalsPanel({
  today,
  daily,
}: {
  today: string;
  daily: number;
}) {
  const [status, setStatus] = useState<GoalStatus | null>(null);
  const [editing, edit] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, fail] = useState(false);
  const [saved, confirmSaved] = useState(false);
  const [revision, refresh] = useState(0);
  useEffect(() => {
    let current = true;
    fail(false);
    getReadingGoals(today)
      .then((s) => {
        if (current) setStatus(s);
      })
      .catch(() => {
        if (current) fail(true);
      });
    return () => {
      current = false;
    };
  }, [today, revision]);
  if (failure && !editing)
    return (
      <button className="hr-btn" onClick={() => refresh(revision + 1)}>
        {tr("Data belum bisa dimuat.")} {tr("Muat Ulang")}
      </button>
    );
  if (!status) return null;
  const g = status.goals;
  const fields = [
    ["daily", tr("Menit per hari"), daily, 1440],
    ["weekly_minutes", tr("Menit per minggu"), g.weekly_minutes, 10080],
    ["weekly_days", tr("Hari aktif per minggu"), g.weekly_days, 7],
    ["monthly_books", tr("Buku selesai per bulan"), g.monthly_books, 1000],
    ["yearly_books", tr("Buku selesai per tahun"), g.yearly_books, 12000],
  ] as const;
  const amounts = [
    status.today_seconds,
    status.week_seconds,
    status.week_days,
    status.month_finished,
    status.year_finished,
  ];
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const value = (k: string) => Number(data.get(k));
    const days = value("challenge");
    const challenge_start = !days
      ? null
      : days === g.challenge_days && !data.has("restart")
        ? g.challenge_start
        : today;
    setSaving(true);
    fail(false);
    try {
      await saveReadingGoals(
        {
          weekly_minutes: value("weekly_minutes"),
          weekly_days: value("weekly_days"),
          monthly_books: value("monthly_books"),
          yearly_books: value("yearly_books"),
          challenge_days: days,
          challenge_start,
        },
        value("daily"),
      );
      useYomiriStore.setState((s) => ({
        settings: {
          ...s.settings,
          daily_goal_minutes: value("daily"),
          updated_at: new Date().toISOString(),
        },
      }));
      edit(false);
      confirmSaved(true);
      refresh((n) => n + 1);
    } catch {
      fail(true);
    } finally {
      setSaving(false);
    }
  }
  return (
    <section className="hr-card space-y-3 rounded-2xl p-4 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Target size={16} />
            {tr("Target & tantangan")}
          </h2>
          <p className="mt-1 text-[var(--hr-text-muted)]">
            {tr("Semua buku · Periode berjalan")}
          </p>
        </div>
        {!editing && (
          <button
            className="hr-pill-btn"
            onClick={() => {
              edit(true);
              confirmSaved(false);
            }}
          >
            {tr("Atur target")}
          </button>
        )}
      </div>
      {editing ? (
        <form className="space-y-4" onSubmit={save}>
          <p>
            {tr("Isi 0 untuk menonaktifkan target. Minggu dimulai pada Senin.")}
          </p>
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {fields.map(([key, label, amount, max]) => (
              <label key={key}>
                {label}
                <input
                  name={key}
                  className="hr-input mt-1 block h-10 w-full px-3 tabular-nums"
                  type="number"
                  inputMode="numeric"
                  min={0}
                  max={max}
                  required
                  defaultValue={amount}
                />
              </label>
            ))}
            <label>
              {tr("Tantangan baca setiap hari")}
              <select
                name="challenge"
                className="hr-select mt-1 block h-10 w-full px-3"
                defaultValue={g.challenge_days}
              >
                <option value={0}>{tr("Tanpa tantangan")}</option>
                {[7, 30].map((d) => (
                  <option key={d} value={d}>
                    {countLabel("hari", d)}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {!!g.challenge_days && (
            <label className="flex items-center gap-2">
              <input
                name="restart"
                type="checkbox"
                style={{ accentColor: "var(--hr-accent)" }}
              />
              {tr("Mulai ulang hari ini")}
            </label>
          )}
          {failure && <p role="alert">{tr("Gagal menyimpan perubahan.")}</p>}
          <div className="flex justify-end gap-2">
            <button
              className="hr-btn"
              type="button"
              disabled={saving}
              onClick={() => {
                edit(false);
                fail(false);
              }}
            >
              {tr("Batal")}
            </button>
            <button className="hr-btn-primary" disabled={saving}>
              {tr("Simpan")}
            </button>
          </div>
        </form>
      ) : (
        <>
          <div className="grid gap-4 [grid-template-columns:repeat(auto-fit,minmax(min(100%,230px),1fr))]">
            {fields.map(
              ([key, label, goal], i) =>
                goal > 0 && (
                  <GoalBar
                    key={key}
                    label={label}
                    current={amounts[i]}
                    goal={goal * (i < 2 ? 60 : 1)}
                    time={i < 2}
                  />
                ),
            )}
            {!!g.challenge_days && (
              <div>
                <GoalBar
                  label={tr("Tantangan baca setiap hari")}
                  current={status.challenge_count}
                  goal={g.challenge_days}
                />
                {status.challenge_end && (
                  <p className="mt-1 text-[var(--hr-text-muted)]">
                    {status.challenge_count >= g.challenge_days
                      ? tr("Tercapai")
                      : today > status.challenge_end
                        ? tr("Berakhir")
                        : tr(
                            "Sampai {0}",
                            new Date(
                              status.challenge_end + "T12:00:00",
                            ).toLocaleDateString(appLocale, {
                              dateStyle: "medium",
                            }),
                          )}
                  </p>
                )}
              </div>
            )}
            {fields.every((f) => !f[2]) && !g.challenge_days && (
              <p>{tr("Target dinonaktifkan")}</p>
            )}
          </div>
          {saved && <p role="status">{tr("Target tersimpan")}</p>}
        </>
      )}
    </section>
  );
}

function GoalBar({
  label,
  current,
  goal,
  time = false,
}: {
  label: string;
  current: number;
  goal: number;
  time?: boolean;
}) {
  return (
    <div>
      <div className="mb-1.5 flex flex-wrap items-center justify-between gap-1">
        <span>{label}</span>
        <strong className="flex items-center gap-1 tabular-nums">
          {current >= goal && <Check size={13} aria-label={tr("Tercapai")} />}
          {tr(
            "{0} dari {1}",
            time ? duration(current) : current,
            time ? duration(goal) : goal,
          )}
        </strong>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-[var(--hr-selected)]">
        <div
          className="h-full rounded-full bg-[var(--hr-accent)]"
          style={{ width: Math.min(100, (current / goal) * 100) + "%" }}
        />
      </div>
    </div>
  );
}
