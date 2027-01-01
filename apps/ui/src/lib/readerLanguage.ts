/** Language hints are local and only used to choose a dictionary direction or installed voice. */
const en = new Set(
  "a an the is are was were this that those these here there as at if then in of to and with from my you they their i book read library it but running for into on or be has have we she he small will many one can when they who would how do not his her what which".split(
    " ",
  ),
);
const id = new Set(
  "saya aku kamu ia dia dari ke pada dengan dan dalam ini itu kami kita anda buku membaca tidak adalah apa bila oleh yang di ada untuk juga mereka namun atau bahwa sudah akan bisa dapat sebagai telah sedang harus ketika sehingga sebuah perpustakaan karena bahasa halaman".split(
    " ",
  ),
);
export function languageOf(text: string, fallback = "id") {
  const sample = text.slice(0, 1500);
  if (/[\u3040-\u30ff]/u.test(sample)) return "ja";
  if (/\p{Script=Hangul}/u.test(sample)) return "ko";
  if (/\p{Script=Han}/u.test(sample)) return "zh";
  if (/\p{Script=Arabic}/u.test(sample)) return "ar";
  const words = normalizeTerm(sample).match(/\p{L}+/gu) ?? [];
  let score = 0;
  for (const word of words) {
    const a = en.has(word) || english.has(word);
    const b = id.has(word) || indonesian.has(word);
    score += Number(a) - Number(b);
  }
  if (score !== 0) return score > 0 ? "en" : "id";
  if (words.length === 1) {
    for (const base of baseForms(words[0])) {
      if (english.has(base) !== indonesian.has(base))
        return english.has(base) ? "en" : "id";
    }
  }
  const tag = fallback.replaceAll("_", "-");
  try {
    return Intl.getCanonicalLocales(tag)[0] ?? "id";
  } catch {
    return "id";
  }
}

const irregular: Record<string, string> = {
  ran: "run",
  written: "write",
  wrote: "write",
  went: "go",
  gone: "go",
  saw: "see",
  seen: "see",
  children: "child",
  men: "man",
  women: "woman",
  feet: "foot",
  better: "good",
  took: "take",
  thought: "think",
  brought: "bring",
  said: "say",
  bookshelves: "bookshelf",
  membaca: "baca",
  menulis: "tulis",
  mempelajari: "ajar",
  belajar: "ajar",
  berlari: "lari",
  melihat: "lihat",
  menyimpan: "simpan",
  mencari: "cari",
};
export function baseForms(query: string) {
  const word = normalizeTerm(query).replace(/^[“‘"'(]+|[”’"').,!?;:]+$/gu, "");
  const repeated = /^(\p{L}{2,})-\1$/u.exec(word);
  if (repeated) return [repeated[1]];
  const forms = new Set<string>();
  if (word && word !== normalizeTerm(query)) forms.add(word);
  if (Object.hasOwn(irregular, word)) forms.add(irregular[word]);
  if (/^[a-z]{4,}$/.test(word)) {
    if (/(ies|ied)$/.test(word)) forms.add(word.slice(0, -3) + "y");
    if (/(ing|ed)$/.test(word)) {
      const root = word.replace(/(ing|ed)$/, "");
      if (/([bdgmnprt])\1$/.test(root)) forms.add(root.slice(0, -1));
      forms.add(root);
      forms.add(root + "e");
    }
    if (/(ses|ches|xes|shes|zes)$/.test(word)) forms.add(word.slice(0, -2));
    if (/[^su]s$/.test(word)) forms.add(word.slice(0, -1));
    const stem = word.replace(/(nya|lah|kan|an)$/, "");
    forms.add(stem);
    forms.add(stem.replace(/^(meng|mem|men|ber|ter|per|pe|di|ke)/, ""));
  }
  return [...forms].filter((s) => s.length >= 2 && s !== word).slice(0, 6);
}

// Small, hand-written reading glossary. The user's phrase pack takes precedence.
const pairs =
  "good morning|selamat pagi;good night|selamat malam;thank you|terima kasih;our library|perpustakaan kami;the history of|sejarah;of course|tentu saja;for example|misalnya;in the end|pada akhirnya;once upon a time|pada zaman dahulu;every day|setiap hari;at first|pada awalnya;in the morning|pada pagi hari;in front of|di depan;in order to|untuk;as soon as|segera setelah;on the other hand|di sisi lain;in other words|dengan kata lain;a little|sedikit;a lot of|banyak;as well as|serta;according to|menurut;look for|mencari;look at|melihat;find out|mengetahui;give up|menyerah;take care|hati-hati;turn the page|balik halaman;read a book|membaca buku;read the book|membaca buku itu;the book|buku itu;this book|buku ini;a book|sebuah buku;the library|perpustakaan;the ocean|lautan;the history|sejarah;the world|dunia;the end|tamat;the first chapter|bab pertama;the next day|keesokan harinya;small changes|perubahan kecil;small improvements|perbaikan kecil;when repeated consistently|ketika diulang secara konsisten;can lead to|dapat menghasilkan;remarkable changes|perubahan luar biasa;cognitive dissonance|disonansi kognitif;good|baik;morning|pagi;evening|sore;night|malam;tomorrow|besok;yesterday|kemarin;today|hari ini;day|hari;time|waktu;life|kehidupan;world|dunia;water|air;sea|laut;ocean|lautan;island|pulau;light|cahaya;sky|langit;earth|bumi;sun|matahari;rain|hujan;home|rumah;door|pintu;window|jendela;school|sekolah;student|siswa;teacher|guru;friend|teman;child|anak;man|pria;woman|wanita;person|orang;name|nama;love|cinta;hope|harapan;happy|senang;story|cerita;book|buku;chapter|bab;page|halaman;library|perpustakaan;collection|koleksi;history|sejarah;author|penulis;reader|pembaca;read|membaca;reading|membaca;learn|belajar;write|menulis;word|kata;phrase|frasa;sentence|kalimat;language|bahasa;music|musik;voice|suara;sound|bunyi;meaning|arti;question|pertanyaan;answer|jawaban;example|contoh;knowledge|pengetahuan;science|ilmu;research|penelitian;study|belajar;result|hasil;data|data;change|perubahan;idea|gagasan;think|berpikir;know|tahu;understand|memahami;say|berkata;listen|mendengarkan;hear|mendengar;see|melihat;find|menemukan;run|berlari;go|pergi;come|datang;walk|berjalan;take|mengambil;give|memberi;open|membuka;close|menutup;want|ingin;need|perlu;like|suka;make|membuat;help|membantu;start|mulai;stop|berhenti;small|kecil;big|besar;long|panjang;short|pendek;old|lama;new|baru;first|pertama;last|terakhir;one|satu;two|dua;three|tiga;many|banyak;hello|halo;yes|ya;no|tidak;i|saya;you|kamu;we|kami;they|mereka;he|dia;she|dia;this|ini;that|itu;is|adalah;are|adalah;can|dapat;will|akan;must|harus;not|tidak;always|selalu;often|sering;never|tidak pernah;very|sangat;more|lebih;in|di;with|dengan;and|dan;or|atau;but|tetapi;if|jika;then|kemudian;when|ketika;before|sebelum;after|setelah;to|ke;from|dari;for|untuk;because|karena;about|tentang;where|di mana;why|mengapa;how|bagaimana;what|apa;who|siapa"
    .split(";")
    .map((x) => x.split("|"));

const english = new Set(pairs.map(([a]) => a));
const indonesian = new Set(pairs.map(([, b]) => b));
export function normalizeTerm(s: string) {
  return s
    .normalize("NFC")
    .toLowerCase()
    .replace(/[‘’]/gu, "'")
    .replace(/[\u2010\u2011]/gu, "-")
    .trim()
    .replace(/\s+/gu, " ");
}

function tokenize(s: string) {
  return (
    s.match(
      /[\p{L}\p{M}\p{N}]+(?:[-'‘’\u2010\u2011][\p{L}\p{M}\p{N}]+)*|\s+|./gu,
    ) ?? []
  );
}

// Index starts and maximum spans, so punctuation can be part of a phrase,
// without matching "chapter 2" in "chapter 20" or skipping separators.
export function phrasebook(pack: [string, string][], reverse: boolean) {
  const map = new Map<string, string>();
  const spans = new Map<string, number>();
  for (const rows of [pairs, pack]) {
    for (const [a, b] of rows) {
      const key = normalizeTerm(reverse ? b : a);
      if (!key || (rows !== pack && map.has(key))) continue;
      map.set(key, reverse ? a : b);
      const first = tokenize(key)[0];
      if (!first) continue;
      spans.set(first, Math.max(spans.get(first) ?? 0, key.length));
    }
  }
  return (text: string) => {
    const tokens = tokenize(text);
    const keys = tokens.map((t) => (/^\s/u.test(t) ? " " : normalizeTerm(t)));
    let missing = 0,
      matched = 0,
      out = "";
    for (let i = 0; i < tokens.length; i++) {
      const term = keys[i];
      let best = map.get(term),
        end = i,
        key = term;
      const span = spans.get(term) ?? 0;
      for (let j = i + 1; j < tokens.length && key.length < span; j++) {
        key += keys[j];
        const value = map.get(key);
        if (value) {
          best = value;
          end = j;
        }
      }
      const word = /\p{L}/u.test(term);
      if (!best && word) {
        for (const base of baseForms(term)) {
          best = map.get(base);
          if (best) break;
        }
      }
      if (best) {
        out += best;
        matched++;
        i = end;
      } else {
        out += tokens[i];
        if (word) missing++;
      }
    }
    return { text: out, missing, matched };
  };
}

/** Direction and phrase indexes belong to one immutable installed pack. */
export function createGlossary(pack: [string, string][]) {
  const left = new Set<string>(),
    right = new Set<string>();
  for (const [a, b] of pack) {
    left.add(normalizeTerm(a));
    right.add(normalizeTerm(b));
  }
  let forward: ReturnType<typeof phrasebook> | undefined;
  let backward: ReturnType<typeof phrasebook> | undefined;
  return {
    language(text: string, fallback: string) {
      const key = normalizeTerm(text);
      if (left.has(key) !== right.has(key)) return left.has(key) ? "en" : "id";
      return languageOf(text, fallback);
    },
    translator(reverse: boolean) {
      if (reverse) return (backward ??= phrasebook(pack, true));
      return (forward ??= phrasebook(pack, false));
    },
  };
}
