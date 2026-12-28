import { english } from "./en.ts";

export const APP_LANGUAGES = [
  { id: "id", name: "Bahasa Indonesia" },
  { id: "en", name: "English" },
] as const;

type AppLocale = (typeof APP_LANGUAGES)[number]["id"];
export type Message = keyof typeof english;

const singular = {
  buku: "book",
  kata: "word",
  hari: "day",
  "hari aktif": "active day",
  pencapaian: "milestone",
  catatan: "note",
  penanda: "bookmark",
  hasil: "result",
  halaman: "page",
  "buku tersedia secara lokal": "book available locally",
} satisfies Partial<Record<Message, string>>;

export function countLabel(key: keyof typeof singular, count: number): string {
  const label = appLocale === "en" && count === 1 ? singular[key] : tr(key);
  return count.toLocaleString(appLocale) + " " + label;
}

export function displayAuthor(author?: string | null): string {
  return !author || author === "Penulis Tidak Diketahui"
    ? tr("Penulis tidak diketahui")
    : author;
}

export function normalizeLocale(value: string | null | undefined): AppLocale {
  const language = value?.toLowerCase().split(/[-_]/)[0];
  return APP_LANGUAGES.find(({ id }) => id === language)?.id ?? "id";
}

function translator(locale: AppLocale) {
  return (key: Message, ...values: (string | number)[]): string => {
    const message = locale === "en" ? (english[key] ?? key) : key;
    if (!values.length) return message;
    return message.replace(/\{(\d+)\}/g, (token, index: string) =>
      values[Number(index)] === undefined
        ? token
        : String(values[Number(index)]),
    );
  };
}

// App observes settings. Keep async actions and non-React helpers on the same
// locale without reloading the reader or remounting the settings panel.
export let appLocale: AppLocale = "id";
export let tr = translator(appLocale);

export function setAppLocale(value: string) {
  const next = normalizeLocale(value);
  if (next === appLocale) return;
  appLocale = next;
  tr = translator(next);
}

// Only for built-in catalog labels and storage categories, never user content.
export function builtinLabel(source: string): string {
  return Object.hasOwn(english, source) ? tr(source as Message) : source;
}
