import { create } from "zustand";
import {
  changeLibrary,
  libraryOptions,
  initialLibraryOptions,
  clearCatalogSession,
  type LibraryChange,
  type ShelfFilters,
  type LibraryOptions,
} from "../lib/tauri";
import { useYomiriStore } from "./useYomiriStore";

type Page = "shelves" | "pick" | "results" | null;
interface Discovery {
  page: Page;
  filters: ShelfFilters;
  pages: boolean;
  limit: number;
  skip: string[];
  options: LibraryOptions;
  seed: string;
  returnTo?: { top: number; key: string };
}
const initial: Discovery = {
  page: null,
  filters: {},
  pages: false,
  limit: 18,
  skip: [],
  options: initialLibraryOptions,
  seed: "",
};
export const useDiscovery = create<Discovery>(() => initial);
export const updateDiscovery = useDiscovery.setState;
let revision = 0;
export function report(error: unknown) {
  useYomiriStore.getState().setStatusMessage(String(error));
}
export async function refreshOptions() {
  const id = ++revision;
  try {
    const options = await libraryOptions();
    if (id === revision) updateDiscovery({ options });
  } catch (e) {
    report(e);
  }
}
export async function edit(change: LibraryChange) {
  try {
    await changeLibrary(change);
    await refreshOptions();
    return true;
  } catch (e) {
    report(e);
    return false;
  }
}
export function clearDiscovery() {
  revision++;
  updateDiscovery({ ...initial, returnTo: undefined }, true);
  useYomiriStore.setState({ searchQuery: "" });
  void clearCatalogSession().catch(report);
}
export function closeDiscovery() {
  updateDiscovery({
    page: null,
    filters: {},
    pages: false,
    limit: 18,
    returnTo: undefined,
  });
  useYomiriStore.setState({ searchQuery: "" });
}
export function toCatalog(seed: string) {
  updateDiscovery({ seed, page: null, filters: {}, returnTo: undefined });
  useYomiriStore.getState().setActiveNav("catalog");
}
