/** Only an explicit user action adds a live transfer. Saved references never start the pump. */
import { create } from "zustand";
import {
  type OpdsEntry,
  type OpdsLink,
  downloadOpdsBook,
  cancelCatalogTransfer,
  saveCatalogReference,
} from "../lib/tauri";
import { useYomiriStore } from "./useYomiriStore";
import { refreshOptions, useDiscovery, report } from "./useDiscovery";
import { tr } from "../lib/i18n";

interface Job {
  entry: OpdsEntry;
  link: OpdsLink;
  status: "waiting" | "running" | "failed" | "cancelled" | "done";
  error?: string;
  progress?: [number, number | null];
  book?: string;
}
export const useTransfers = create<{ jobs: Job[] }>(() => ({ jobs: [] }));
let active = false;
let generation = 0;
export function stopTransfers() {
  generation++;
  useTransfers.setState({ jobs: [] });
}
function patch(job: Job, fields: Partial<Job>) {
  useTransfers.setState((s) => ({
    jobs: s.jobs.map((j) =>
      j.link.token === job.link.token ? { ...j, ...fields } : j,
    ),
  }));
}
function find(key: string) {
  return useDiscovery.getState().options.saved.find((v) => v.key === key);
}
export async function rememberTitle(
  entry: OpdsEntry,
  wanted: boolean,
  pending?: string | null,
) {
  const { key, token } = entry.discovery;
  await saveCatalogReference(
    key,
    token,
    wanted,
    pending === undefined ? (find(key)?.pending ?? null) : pending,
  );
  await refreshOptions();
}
export async function enqueue(entry: OpdsEntry, link: OpdsLink) {
  const id = generation;
  const key = entry.discovery.key;
  const busy = () =>
    useTransfers
      .getState()
      .jobs.some(
        (j) =>
          j.entry.discovery.key === key &&
          ["waiting", "running"].includes(j.status),
      );
  if (busy() || !link.token || !link.format_ext) return;
  try {
    await saveCatalogReference(
      key,
      link.token,
      find(key)?.wanted ?? false,
      link.format_ext,
    );
    await refreshOptions();
    if (generation !== id || busy()) return;
    useTransfers.setState((s) => ({
      jobs: [
        ...s.jobs.filter((j) => j.entry.discovery.key !== key),
        { entry, link, status: "waiting" },
      ],
    }));
    void pump();
  } catch (e) {
    report(e);
  }
}
async function finish(job: Job) {
  const key = job.entry.discovery.key;
  await saveCatalogReference(key, null, find(key)?.wanted ?? false, null).catch(
    report,
  );
  await refreshOptions();
}
export async function cancel(job: Job) {
  if (job.status === "running") {
    await cancelCatalogTransfer(job.link.token).catch(report);
    return;
  }
  patch(job, { status: "cancelled" });
  await finish(job);
}
async function pump() {
  if (active) return;
  active = true;
  try {
    for (;;) {
      const job = useTransfers
        .getState()
        .jobs.find((j) => j.status === "waiting");
      if (!job) break;
      const id = generation;
      patch(job, { status: "running" });
      try {
        const [book, duplicate] = await downloadOpdsBook(
          job.link.token,
          (progress) => {
            if (generation === id) patch(job, { progress });
          },
        );
        if (generation !== id) continue;
        patch(job, { status: "done", book: book.id });
        await finish(job);
        await useYomiriStore.getState().refreshLibrary().catch(report);
        if (generation === id)
          report(
            book.title +
              (duplicate
                ? tr(" sudah ada di pustaka.")
                : tr(" ditambahkan ke pustaka.")),
          );
      } catch (e) {
        if (generation !== id) continue;
        if (String(e).includes("dibatalkan")) {
          patch(job, { status: "cancelled" });
          await finish(job);
        } else patch(job, { status: "failed", error: String(e) });
      }
    }
  } finally {
    active = false;
  }
}
