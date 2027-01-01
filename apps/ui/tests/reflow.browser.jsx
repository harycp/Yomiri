// Manual browser integration fixture. Open /tests/reflow.browser.html on the local Vite server.
// Use a real PDF stream, embedded raster text and vector paths without loading a user's vault.
import { locateExample } from "../src/lib/highlightEngine";
import { createRoot } from "react-dom/client";
import { ReaderWorkspace } from "../src/components/reader/ReaderWorkspace";
import {
  saveLibraryChanges,
  useYomiriStore,
} from "../src/store/useYomiriStore";
import "../src/styles/yomiri-theme.css";

import { setupPdf } from "./syntheticPdf.mjs";
const profiles = new URLSearchParams(location.search).has("profiles");
const resources = new URLSearchParams(location.search).has("resources");
const pageCount = resources ? 240 : 1;
const { book, tab, bytes } = setupPdf(useYomiriStore, pageCount);
const root = createRoot(document.getElementById("root"));
if (profiles) {
  // Exercise the real reader without opening a user's vault.
  const text = Array.from(
    { length: 140 },
    (_, i) =>
      "<p>Paragraf " +
      (i + 1) +
      ". Setiap halaman menghadirkan cerita tentang laut, kepulauan dan perpustakaan di pesisir.</p>",
  ).join("");
  const references = new URLSearchParams(location.search).has("references");
  const chapters = references
    ? [
        '<a href="sample1#late" role="doc-noteref">[1]</a> <a href="sample2#target">Next target</a> <a href="#inline" role="doc-noteref">[2]</a><aside id="inline" role="doc-footnote"><b>Inline footnote</b> <a href="#end">source</a></aside>' +
          text,
        '<aside role="doc-footnote" id="late">Late footnote</aside>' + text,
        text + '<p id="target">Last paragraph</p>',
      ]
    : new URLSearchParams(location.search).has("chapters")
      ? ["Bab pertama.", "", "Bab terakhir."]
      : null;
  const demo = { ...book, format: "epub", layout: "reflowable" };
  const sample = {
    ...tab,
    session: {
      ...tab.session,
      book: demo,
      metadata: demo,
      sections: chapters
        ? chapters.map((_, index) => ({
            index,
            href: "sample" + index,
            title: "Bab " + index,
          }))
        : tab.session.sections,
      layout: "reflowable",
    },
  };
  const state = useYomiriStore.getState();
  useYomiriStore.setState({
    activeTabId: demo.id,
    openTabs: [sample],
    books: [demo],
    settings: {
      ...state.settings,
      typography: {
        ...state.settings.typography,
        page_turn_sound: false,
        page_turn_mode: "none",
        reader_options: {
          touchpad: true,
          pinch: true,
          chapters: true,
          brightnessSwipe: true,
        },
      },
    },
  });
  let style = null;
  let listening = null;
  const speech = [];
  if (new URLSearchParams(location.search).has("speech")) {
    Object.defineProperty(window, "speechSynthesis", {
      configurable: true,
      value: {
        getVoices: () => [
          { voiceURI: "test", name: "Test", localService: true, lang: "id-ID" },
        ],
        cancel() {},
        speak(utterance) {
          speech.push(utterance);
          utterance.onstart?.();
        },
      },
    });
    Object.defineProperty(window, "SpeechSynthesisUtterance", {
      configurable: true,
      value: class {
        constructor(text) {
          this.text = text;
        }
      },
    });
  }
  const history = [];
  const saved = [];
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const events = [];
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args) => {
      if (cmd === "get_book_section")
        return {
          index: args.sectionIndex,
          href: chapters ? "sample" + args.sectionIndex : "sample",
          html: references
            ? chapters[args.sectionIndex]
            : chapters
              ? "<p>" + chapters[args.sectionIndex] + "</p>"
              : text,
          scoped_css: [],
          base_path: "",
        };
      if (cmd === "get_book_style_override") return style;
      if (cmd === "translation_pack")
        return [["coastal library", "perpustakaan pesisir"]];
      if (cmd === "reader_state") {
        const change = args.change;
        if (change?.kind === "lookup") {
          if (change.word === "slow") await wait(210);
          history.unshift(change.word);
        }
        if (change?.kind === "clear_history") history.length = 0;
        if (change?.kind === "listen") listening = change.position;
        if (change?.kind === "finish") listening = null;
        return { history: [...history], searches: [], listening };
      }
      if (cmd === "save_vocab_example" || cmd === "upsert_vocab_word") {
        saved.push(args);
        await wait(330);
        return { id: "vocab" };
      }
      if (cmd === "lookup_dictionary_word") {
        const query = args.query;
        if (query === "slow") await wait(300);
        const rows =
          query === "laut"
            ? ["sea", "ocean"]
            : query === "slow"
              ? ["stale"]
              : query === "run"
                ? ["berlari"]
                : [];
        return {
          query,
          suggestions: [],
          entries: rows.map((text, i) => ({
            dictionary_id: String(i),
            dictionary_name: "Dictionary " + i,
            headword: query,
            html: "<p>" + text + "</p>",
            plain_text: text,
            scoped_css: [],
          })),
        };
      }
      if (cmd.startsWith("list_")) return [];
      if (
        [
          "save_book_style_override",
          "delete_book_style_override",
          "save_settings",
        ].includes(cmd)
      ) {
        events.push(cmd);
        await new Promise((resolve) => setTimeout(resolve, 70));
        if (window.demo.fail) throw Error("Simulated storage failure");
        if (cmd !== "save_settings") style = args.overrideCfg ?? null;
        return style;
      }
      return null;
    },
  };
  function DemoReader({ suspended }) {
    const current = useYomiriStore((s) => s.openTabs[0]);
    return (
      <ReaderWorkspace
        key={current.bookId}
        tab={current}
        suspended={suspended}
      />
    );
  }
  function render(suspended = false) {
    root.render(<DemoReader suspended={suspended} />);
  }
  window.demo = {
    events,
    render,
    store: useYomiriStore,
    getStyle: () => style,
    verify: verifyProfiles,
    saved,
    history,
    verifyDictionary,
    verifyStudy,
    verifyReferences,
    speech,
    cursor: () => listening,
    verifySpeech,
    verifyNative,
    verifyChapters,
    verifyDesktop,
  };
  render();
} else if (resources) {
  book.cover_hash = "fixture";
  function ResourceReader() {
    const current = useYomiriStore((s) => s.openTabs[0]);
    return <ReaderWorkspace tab={current} suspended={false} />;
  }
  const { configurePdfRetention, releaseIdleResources } = await import(
    "../src/lib/pdfRetention"
  );
  configurePdfRetention(0);
  root.render(<ResourceReader />);
  window.verifyResources = async () => {
    const { acquirePdfDocument } = await import("../src/lib/pdfDocumentCache");
    const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const check = (ok, label) => {
      if (!ok) throw Error(label);
    };
    const wait = async (fn, label) => {
      for (let i = 0; i < 160; i++) {
        if (fn()) return;
        await sleep(50);
      }
      const container =
        document.querySelector("[data-pdf-page]")?.parentElement.parentElement;
      throw Error(
        label +
          " current " +
          current() +
          " scroll " +
          [
            container?.scrollTop,
            container?.clientHeight,
            container?.scrollHeight,
          ] +
          " " +
          document.body.innerText.slice(0, 160),
      );
    };
    const current = () => useYomiriStore.getState().openTabs[0].currentSection;
    const jump = (i) => useYomiriStore.getState().setTabSection(book.id, i);
    const surface = (i) =>
      document.querySelector('[data-pdf-page="' + i + '"]');
    const ready = (i) =>
      surface(i)?.querySelector(".hr-pdf-text-layer span") ||
      surface(i)?.querySelector("span[role=presentation]");
    const press = async (name) => {
      const button = () =>
        Array.from(document.querySelectorAll("button")).find(
          (b) => b.textContent.trim() === name,
        );
      await wait(button, name);
      button().click();
    };
    await wait(() => ready(0), "First page");
    const doc = async (id = book.id, origin = location.origin) => {
      const lease = await acquirePdfDocument(id, origin);
      lease.release();
      return lease.doc;
    };
    const initial = await doc();
    await press("Gulir");
    await wait(() => surface(1) && ready(0), "Scroll mode");
    const stage = surface(0).parentElement.parentElement;
    const old = surface(0).querySelector("canvas");
    const verify = async (index) => {
      await wait(() => current() === index && ready(index), "Jump to " + index);
      await sleep(160);
      check(
        current() === index,
        "Position changed after rendering " + index + " to " + current(),
      );
      const rect = surface(index)?.getBoundingClientRect();
      const viewport = stage.getBoundingClientRect();
      check(
        rect && rect.top < viewport.bottom && rect.bottom > viewport.top,
        "Page outside viewport " +
          index +
          " " +
          rect?.top +
          " at " +
          stage.scrollTop,
      );
      const pages = [...stage.querySelectorAll("[data-pdf-page]")];
      check(
        pages.length <= 12 && pages.length >= 2,
        "Window size " + pages.length,
      );
      const pixels = pages
        .map((p) => p.querySelector("canvas"))
        .reduce((n, c) => n + c.width * c.height, 0);
      check(pixels > 0 && pixels <= 12_000_000, "Backing store " + pixels);
    };
    jump(48);
    await verify(48);
    await saveLibraryChanges();
    const position = () => useYomiriStore.getState().progressByBookId[book.id];
    check(
      position()?.page === 49 &&
        position()?.chapter_index === 48 &&
        position()?.percentage === 20.42,
      "Save page 49 before the reader debounce",
    );
    check(
      !old.isConnected && !old.width && !old.height,
      "Previous canvas retained",
    );
    for (const i of [190, 30, 176, 2, 208, 117]) {
      jump(i);
      await sleep(16);
    }
    await verify(117);
    stage.scrollTop = stage.scrollHeight;
    await verify(pageCount - 1);
    stage.scrollTop = 0;
    await verify(0);
    await saveLibraryChanges();
    check(
      position()?.page === 1 && position()?.chapter_index === 0,
      "Save deliberate return to the first PDF page",
    );
    releaseIdleResources();
    check((await doc()) === initial, "Active PDF dropped");
    await press("Teks");
    await wait(() => document.querySelector("#yomiri-prose-root p"), "Reflow");
    check((await doc()) === initial, "Reflow reloaded PDF");
    await press("Asli");
    await wait(() => ready(0), "Original");
    check((await doc()) === initial, "Original reloaded PDF");
    for (const limit of [0, 1, 2, 4]) {
      configurePdfRetention(limit);
      const first = await doc("comparison");
      const second = await doc("comparison");
      check((first === second) === limit > 0, "Idle retention " + limit);
      releaseIdleResources();
      check((await doc("comparison")) !== second, "Idle eviction");
      check((await doc()) === initial, "Lost open book");
    }
    configurePdfRetention(0);
    window.measurePage = async (index) => {
      const start = performance.now();
      jump(index);
      await wait(
        () => current() === index && ready(index),
        "Long run " + index,
      );
      const pages = [...document.querySelectorAll("[data-pdf-page]")];
      const pixels = pages.reduce((sum, page) => {
        const canvas = page.querySelector("canvas");
        return sum + (canvas ? canvas.width * canvas.height : 0);
      }, 0);
      check(
        pages.length <= 12 && pixels > 0 && pixels <= 12_000_000,
        "PDF retention",
      );
      return performance.now() - start;
    };
    return "PASS";
  };
} else root.render(<ReaderWorkspace tab={tab} suspended={false} />);

// Run once on a fresh ?profiles page. Compare text and visible blocks, since
// changing typography intentionally changes the total number of pages.
async function verifyProfiles() {
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const state = useYomiriStore.getState;
  const prose = () => document.querySelector("#yomiri-prose-root");
  const xpath = () => state().progressByBookId.synthetic?.xpath;
  const visible = () => {
    const view = document
      .querySelector(".hr-paginated-viewport")
      .getBoundingClientRect();
    return (
      [...prose().querySelectorAll("p")].findIndex((p) =>
        [...p.getClientRects()].some(
          (r) =>
            r.right > view.left &&
            r.left < view.right &&
            r.bottom > view.top &&
            r.top < view.bottom,
        ),
      ) + 1
    );
  };
  const turn = () =>
    prose().dispatchEvent(
      new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: 105 }),
    );
  const check = (pass, name) => {
    if (!pass) throw Error(name);
  };
  const original = state().settings.typography;
  await pause(700);
  for (let i = 0; i < 3; i++) {
    turn();
    await pause(250);
  }
  await pause(650);
  const before = xpath();
  const first = visible();
  check(first > 1 && before, "Page turn");
  window.demo.fail = true;
  try {
    check(
      !(await state().updateTypography({ font_size_px: 26 })),
      "Expected failed storage",
    );
    check(
      state().settings.typography.font_size_px === original.font_size_px,
      "Style rollback",
    );
  } finally {
    window.demo.fail = false;
  }
  for (const style of [
    { font_size_px: 21 },
    { view_mode: "scroll" },
    original,
  ]) {
    check(await state().updateTypography(style), "Profile update");
    await pause(730);
    check(xpath() === before, "Lost position during profile change");
  }
  check(visible() === first, "Different text after profile reset");
  turn();
  await pause(60);
  const moved = visible();
  check(moved > first, "Position did not advance");
  await state().updateTypography({ font_size_px: 23 });
  await pause(720);
  await state().updateTypography(original);
  await pause(720);
  check(
    visible() === moved && xpath() !== before,
    "Stale position after a rapid change",
  );
  return "PASS";
}

// Start on a fresh ?profiles page. Exercise the real selection popover and
// deliberately let the previous save and dictionary request finish late.
async function verifyDictionary() {
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const ensure = (ok, name) => {
    if (!ok) throw Error(name);
  };
  const button = (label) =>
    [...document.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === label,
    );
  const p = document.querySelector("#yomiri-prose-root p");
  const start = p.textContent.indexOf("laut");
  window
    .getSelection()
    .setBaseAndExtent(p.firstChild, start, p.firstChild, start + 4);
  p.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
  await pause(380);
  button("Arti").click();
  await pause(300);
  const panel = document.querySelector('[role=dialog][aria-label="Arti"]');
  const text = () => panel.textContent;
  const enter = async (value) => {
    const input = panel.querySelector("input");
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    ).set.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await pause(30);
    input.form.requestSubmit();
    await pause(55);
  };
  ensure(text().includes("Indonesia ke Inggris"), "Direction");
  button("Baca dua bahasa").click();
  await pause(60);
  ensure(
    text().includes("sea") && text().includes("Paragraf 1"),
    "Source and parallel text",
  );
  button("Pilih arti ini").click();
  await pause(55);
  button("Simpan ke Kosakata").click();
  await pause(40);
  await enter("slow");
  panel.querySelector("summary").click();
  button("Hapus riwayat").click();
  await enter("running");
  await pause(520);
  const saved = window.demo.saved[0];
  ensure(
    saved.definition === "ocean" &&
      saved.example.anchor.text_quote.exact === "laut",
    "Selected entry and source anchor",
  );
  const source = document.createElement("p");
  const example = saved.example.anchor;
  source.textContent = "📚 " + p.textContent;
  ensure(
    locateExample(source, example)?.toString() === "laut",
    "Shifted UTF-16 example",
  );
  source.textContent = "laut dan laut";
  ensure(!locateExample(source, example), "Ambiguous example");
  source.textContent = "satu dua tiga empat salah";
  ensure(
    !locateExample(source, {
      ...example,
      text_quote: { exact: "satu dua tiga empat lima", prefix: "", suffix: "" },
    }),
    "Only the first words matched",
  );
  ensure(
    !text().includes("stale") &&
      text().includes("berlari") &&
      text().includes("Bentuk dasar"),
    "Stale lookup",
  );
  ensure(!button("Simpan ke Kosakata").disabled, "Stale save");
  ensure(window.demo.history.join() === "running", "Ordered history clear");
  await enter("perpustakaan pesisir");
  ensure(text().includes("coastal library"), "Reverse translation pack");
  return "PASS";
}

// ?profiles&speech uses the actual reader and a silent, manually driven local voice.
async function verifySpeech() {
  const { speech, cursor, render } = window.demo;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const check = (ok, name) => {
    if (!ok) throw Error(name);
  };
  const click = async (title) => {
    const button = document.querySelector('button[title="' + title + '"]');
    check(button && !button.disabled, title);
    button.click();
    await pause(170);
  };
  const root = document.querySelector("#yomiri-prose-root");
  const p = root.querySelectorAll("p")[3];
  const before = root.textContent;
  const at = p.textContent.indexOf("laut");
  window
    .getSelection()
    .setBaseAndExtent(p.firstChild, at, p.firstChild, at + 4);
  p.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
  await pause(350);
  await click("Bacakan dari teks ini");
  const mark = () => Array.from(CSS.highlights.get("hr-read-aloud"))[0];
  check(
    speech.length === 1 && p.contains(mark().startContainer),
    "Repeated term selection",
  );
  check(
    mark().toString() === speech[0].text && speech[0].text.endsWith("laut,"),
    "Clause highlight",
  );
  const old = speech[0].onend;
  await click("Jeda");
  const original = cursor().index;
  await click("Kalimat berikutnya");
  old();
  await pause(430);
  check(
    speech.length === 1 && cursor().index === original + 1,
    "Paused skip and stale completion",
  );
  await click("Berhenti");
  await click("Baca suara (dengarkan buku)");
  check(speech.length === 2 && cursor().index === original + 1, "Resume");
  speech[1].onend();
  old();
  for (let i = 0; i < 20 && speech.length < 3; i++) await pause(60);
  await pause(120);
  check(
    speech.length === 3 && cursor().index === original + 2,
    "Exactly one advance",
  );
  const error = speech.at(-1).onerror;
  error({ error: "interrupted" });
  await pause(180);
  check(
    !!document.querySelector('button[title="Putar"]'),
    "Speech interruption",
  );
  await click("Putar");
  render(true);
  await pause(200);
  check(!!document.querySelector('button[title="Putar"]'), "Suspended");
  render(false);
  await pause(180);
  check(speech.length === 4, "No automatic playback after unlock");
  await click("Putar");
  await click("Kecepatan & waktu tidur");
  const now = Date.now;
  try {
    [...document.querySelectorAll("button")]
      .find((b) => b.textContent.trim() === "15 mnt")
      .click();
    await pause(130);
    Date.now = () => now() + 16 * 60000;
    await pause(1300);
    check(
      !!document.querySelector('button[title="Putar"]'),
      "Sleep while a sentence is playing",
    );
  } finally {
    Date.now = now;
  }
  check(root.textContent === before, "Document untouched");
  return "PASS";
}

async function verifyNative() {
  const { NativeSpeech } = await import("../src/lib/nativeSpeech");
  const bridge = new NativeSpeech();
  const mock = window.__TAURI_INTERNALS__;
  const original = mock.invoke;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const sent = [],
    positions = [],
    reasons = [];
  const check = (ok, name) => {
    if (!ok) throw Error(name);
  };
  let state = "loading",
    index = 0;
  mock.invoke = async (cmd, args) => {
    if (cmd !== "reader_audio") return original(cmd, args);
    const req = args.request;
    sent.push(req);
    if (req.action === "start") {
      await pause(90);
      state = "loading";
      index = req.index;
    }
    if (req.action === "pause") state = "paused";
    if (req.action === "play") state = "playing";
    if (req.action === "stop") state = "stopped";
    if (req.action === "timer" && req.deadline === 99) throw Error("offline");
    return { state, index };
  };
  const start = () =>
    bridge.play(
      "synthetic",
      1,
      [
        { text: "one", lang: "en", pause: 0 },
        { text: "two", lang: "en", pause: 0 },
      ],
      12000,
      12001,
      1,
      null,
      null,
      true,
      (i, p) => positions.push([i, p]),
      (why) => reasons.push(why),
    );
  try {
    start();
    bridge.control("pause");
    await pause(240);
    check(
      sent[0].index === 1 &&
        sent[0].offset === 12000 &&
        positions.length === 1 &&
        positions[0].join() === "12001,false",
      "Pause during startup",
    );
    bridge.control("play");
    await pause(60);
    check(positions.at(-1).join() === "12001,true", "Resume");
    start();
    bridge.stop();
    start();
    await pause(350);
    check(
      sent
        .slice(-3)
        .map((r) => r.action)
        .join() === "start,stop,start" && reasons.length === 0,
      "Ordered replacement",
    );
    state = "sleep";
    index = 0;
    await pause(480);
    check(
      reasons.join() === "sleep" && positions.at(-1).join() === "12000,false",
      "Background deadline",
    );
    start();
    bridge.update(99, true);
    await pause(220);
    check(
      !bridge.active &&
        reasons.join() === "sleep,error" &&
        sent.at(-1).action === "stop",
      "Failed timer stops session",
    );
    return "PASS";
  } finally {
    bridge.stop();
    mock.invoke = original;
  }
}

async function verifyChapters() {
  const { speech, cursor, store } = window.demo;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const check = (ok, name) => {
    if (!ok) throw Error(name);
  };
  const click = async (title) => {
    const b = document.querySelector('button[title="' + title + '"]');
    check(b, title);
    b.click();
    await pause(160);
  };
  const chapter = () => store.getState().openTabs[0].currentSection;
  await click("Baca suara (dengarkan buku)");
  await click("Kecepatan & waktu tidur");
  [...document.querySelectorAll("button")]
    .find((b) => b.textContent.trim() === "Akhir bab")
    .click();
  await pause(100);
  speech.at(-1).onend();
  await pause(800);
  check(
    chapter() === 0 &&
      speech.length === 1 &&
      document.querySelector('button[title="Putar"]'),
    "Stop at chapter boundary",
  );
  await click("Putar");
  speech.at(-1).onend();
  for (let i = 0; i < 40 && speech.length < 3; i++) await pause(100);
  check(
    chapter() === 2 &&
      speech.length === 3 &&
      speech.at(-1).text === "Bab terakhir.",
    "Skip empty chapter",
  );
  check(cursor()?.chapter === 2 && cursor()?.index === 0, "New chapter cursor");
  speech.at(-1).onend();
  await pause(800);
  check(!cursor() && speech.length === 3, "End of book");
  return "PASS";
}

async function verifyDesktop() {
  const { OfflineSpeechController } = await import(
    "../src/lib/speechController"
  );
  const { readerState } = await import("../src/lib/tauri");
  const mock = window.__TAURI_INTERNALS__,
    original = mock.invoke;
  const Audio = window.Audio;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const events = [],
    players = [];
  const ctrl = new OfflineSpeechController();
  try {
    mock.invoke = async (cmd, args) => {
      if (cmd === "synthesize_system_speech") {
        if (args.text === "slow") await pause(120);
        return [1, 2, 3];
      }
      if (cmd === "reader_state" && args.change?.kind === "listen")
        await pause(100);
      return original(cmd, args);
    };
    window.Audio = class {
      constructor() {
        players.push(this);
      }
      async play() {
        if (players.length === 2) {
          this.onerror();
          throw Error("audio unavailable");
        }
      }
      pause() {}
    };
    const speak = (text) =>
      ctrl.speakText({
        text,
        rate: 1,
        langHint: "id",
        voiceUri: "native:test",
        onStarted: () => events.push("started"),
        onFinished: () => events.push("end"),
        onError: () => events.push("error"),
      });
    speak("slow");
    speak("current");
    await pause(200);
    const end = players[0].onended;
    end();
    end();
    speak("fault");
    await pause(90);
    if (
      players.length !== 2 ||
      events.join() !== "started,end,error" ||
      ctrl.isSpeaking
    )
      throw Error("Duplicate or stale playback");
    const save = readerState("synthetic", {
      kind: "listen",
      position: { chapter: 1, index: 2, excerpt: "speech" },
    });
    const finish = readerState("synthetic", { kind: "finish" });
    const reopen = readerState("synthetic");
    const [, , state] = await Promise.all([save, finish, reopen]);
    if (state.listening || window.demo.cursor())
      throw Error("Stale listening position");
    return "PASS";
  } finally {
    ctrl.stop();
    window.Audio = Audio;
    mock.invoke = original;
  }
}

// Start on a fresh ?profiles page. Keep the actual reader, selection,
// navigation and package controls. Simulate only the native IPC replies.
async function verifyStudy() {
  const mock = window.__TAURI_INTERNALS__,
    original = mock.invoke;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const check = (ok, message) => {
    if (!ok) throw Error(message);
  };
  const button = (label, root = document) =>
    [...root.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === label,
    );
  const until = async (fn, label) => {
    for (let i = 0; i < 60; i++) {
      const value = fn();
      if (value) return value;
      await pause(60);
    }
    throw Error(label + " " + document.body.innerText.slice(0, 260));
  };
  const setInput = (input, value) => {
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    ).set.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const fixture = document.createElement("div");
  const host = createRoot(fixture);
  const requests = [];
  let stale,
    removed = 0;
  const review = {
    text: "Setiap halaman menghadirkan cerita tentang laut",
    occurrence_in_section: 1,
  };
  mock.invoke = async (cmd, args) => {
    if (cmd === "study_model") {
      if (args.action === "expand") throw Error("Invalid package");
      if (args.action === "remove") removed++;
      return {
        bytes: removed ? 0 : 4096,
        terms: [],
        cancelled: args.action === "install",
      };
    }
    if (cmd === "reader_packages")
      return [
        {
          id: "book",
          title: "Cerita",
          usage: { sections: 1, bytes: 1024, ocr_bytes: 0 },
        },
      ];
    if (cmd === "list_ocr_languages") throw Error("No language list");
    if (cmd === "study_review")
      return {
        section: 0,
        source: "text",
        recap: {
          previous: review,
          sentences: [review],
          terms: ["laut", "cerita"],
          words: 6,
        },
      };
    if (cmd === "study_book") {
      const request = args.request;
      requests.push(request);
      if (request.query === "laut")
        await new Promise((r) => {
          stale = r;
        });
      const snippets =
        request.query === "laut"
          ? ["STALE"]
          : ["Paragraf 1.", "Paragraf 2.", "Paragraf 2."];
      return {
        next: 1,
        counts: { 0: 3 },
        skipped: 0,
        hits: snippets.map((snippet, i) => ({
          section_index: 0,
          snippet,
          match_text: snippet,
          occurrence_in_section: 0,
          score: 10,
          source: i === 2 ? "ocr" : "text",
          note_id: null,
        })),
      };
    }
    return original(cmd, args);
  };
  try {
    const p = document.querySelectorAll("#yomiri-prose-root p")[1];
    const at = p.textContent.indexOf("laut");
    window
      .getSelection()
      .setBaseAndExtent(p.firstChild, at, p.firstChild, at + 4);
    p.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    (
      await until(
        () => document.querySelector('[aria-label="Tinjau konteks"]'),
        "Selection",
      )
    ).click();
    await until(() => stale, "Assistant did not run");
    setInput(
      document.querySelector('[aria-label="Pertanyaan atau konsep"]'),
      "paragraf",
    );
    const choices = () => [
      ...document.querySelectorAll('input[aria-label^="Bandingkan kutipan"]'),
    ];
    await until(() => choices().length === 2, "Evidence deduplication");
    stale();
    await pause(100);
    check(
      requests.every(
        (r) =>
          r.fence === 0 &&
          r.mode === "related" &&
          r.prefix.endsWith("laut") &&
          !r.prefix.includes("Paragraf 3") &&
          !r.related.length,
      ),
      "Reading boundary",
    );
    check(
      !document.body.innerText.includes("STALE") &&
        document.body.innerText.includes("Menggunakan kata asli"),
      "Stale results or missing fallback",
    );
    for (const checkbox of choices()) {
      checkbox.click();
      await pause(60);
    }
    await until(() => button("Reset"), "Comparison");
    button("Reset").click();
    await pause(80);
    check(!choices().some((c) => c.checked), "Reset comparison");
    const exercise = () =>
      [...document.querySelectorAll("summary")].find((s) =>
        s.textContent.includes("Latihan ingatan"),
      );
    exercise().click();
    const next = [...document.querySelectorAll("button")].find((b) =>
      b.textContent.includes("Soal berikutnya"),
    );
    next.click();
    await pause(100);
    check(
      exercise().textContent.includes("cerita") &&
        !exercise().parentElement.open,
      "Answers leaked across questions",
    );
    button(review.text).click();
    await pause(250);
    const range = CSS.highlights.get("hr-search-active")?.values().next().value;
    check(range && p.contains(range.startContainer), "Second occurrence");
    const { ReaderPackages } = await import(
      "../src/components/library/ReaderPackages"
    );
    document.body.append(fixture);
    host.render(<ReaderPackages />);
    await until(
      () => fixture.querySelector('[role="alert"]'),
      "Partial loading",
    );
    check(
      fixture.textContent.includes("Cerita") &&
        fixture.textContent.includes("4 KiB"),
      "Other package data lost",
    );
    fixture.querySelector("summary").click();
    await pause(120);
    const digest = fixture.querySelector('[aria-label="SHA-256"]');
    setInput(digest, "b".repeat(64));
    await pause(70);
    button("Pasang atau ganti", fixture).click();
    await pause(120);
    check(digest.value.length === 64, "Cancelled picker cleared digest");
    button("Hapus Paket kata", fixture).click();
    await pause(60);
    button("Batal", fixture).click();
    await pause(60);
    check(removed === 0, "Unexpected deletion");
    button("Hapus Paket kata", fixture).click();
    await pause(60);
    button("Konfirmasi hapus Paket kata", fixture).click();
    await until(
      () => removed === 1 && !button("Hapus Paket kata", fixture),
      "Removal",
    );
    return "PASS";
  } finally {
    stale?.();
    host.unmount();
    fixture.remove();
    mock.invoke = original;
  }
}

// Fresh ?profiles&references. Exercise the real reader with controlled IPC
// completion order. No test may write to a reader's library.
async function verifyReferences() {
  const mock = window.__TAURI_INTERNALS__,
    original = mock.invoke;
  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const check = (ok, name) => {
    if (!ok) throw Error(name);
  };
  const wait = async (fn, label) => {
    for (let i = 0; i < 75; i++) {
      const value = fn();
      if (value) return value;
      await pause(50);
    }
    throw Error(label + " " + document.body.innerText.slice(0, 280));
  };
  const root = () => document.querySelector("#yomiri-prose-root");
  const button = (label, host = document) =>
    [...host.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === label,
    );
  const panel = () => document.querySelector("[data-reference]");
  const control = (label) =>
    document.querySelector('[aria-label="' + label + '"]');
  const pane = () => panel().querySelector('[tabindex="0"]');
  const article = () =>
    pane().querySelector("div")?.shadowRoot?.querySelector("article");
  const { store } = window.demo;
  const primary = store.getState().openTabs[0].session;
  const other = {
    ...primary.book,
    id: "reference",
    title: "Reference",
    local_path: "sample",
  };
  const otherSession = {
    ...primary,
    book: other,
    toc: [
      {
        id: "reference-bibliography",
        label: "Daftar pustaka",
        section_index: 2,
        href: "sample2#tar%67et",
        children: [],
      },
    ],
  };
  const pdf = {
    ...book,
    id: "comparison",
    title: "Comparison",
    local_path: "pdf",
  };
  store.setState({
    books: [primary.book, other, pdf],
    openTabs: [
      ...store.getState().openTabs,
      { ...tab, bookId: pdf.id, session: { ...tab.session, book: pdf } },
    ],
  });
  let finishNote,
    finishOpen,
    failMarks = true,
    pins = 0,
    opens = 0,
    closes = 0;
  mock.invoke = async (cmd, args) => {
    if (cmd === "reference_book") {
      opens++;
      if (opens === 1) throw Error("Temporary failure");
      await new Promise((r) => {
        finishOpen = r;
      });
      return otherSession;
    }
    if (cmd === "close_book") {
      closes++;
      return;
    }
    if (cmd === "get_book_section" && args.sectionIndex === 1 && !finishNote)
      await new Promise((r) => {
        finishNote = r;
      });
    if (cmd === "get_ocr_page" && args.bookId === pdf.id)
      throw Error("Missing OCR");
    if (cmd === "list_bookmarks" && args.bookId === other.id && failMarks)
      throw Error("Unavailable");
    if (cmd === "create_bookmark") {
      pins++;
      await pause(100);
      return { ...args.bookmark, id: "pinned" };
    }
    return original(cmd, args);
  };
  try {
    const links = root().querySelectorAll("a");
    links[0].click();
    await wait(() => finishNote, "Footnote request");
    links[2].click();
    const note = await wait(() => control("Catatan Kaki"), "Inline footnote");
    finishNote();
    await pause(120);
    const box = note.getBoundingClientRect();
    check(
      box.right <= innerWidth &&
        box.bottom <= innerHeight &&
        note.querySelector("b") &&
        !note.querySelector("a") &&
        note.textContent.includes("Inline footnote"),
      "Late or overflowing footnote",
    );
    note.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    await pause(80);
    links[1].click();
    await wait(() => root()?.querySelector("#target"), "Cross-section jump");
    await pause(500);
    check(
      Math.abs(document.querySelector(".hr-paginated-viewport").scrollLeft) >
        100,
      "Jump clamped to previous chapter",
    );
    button("Kembali").click();
    await wait(() => root()?.querySelector("a"), "Back");
    await pause(200);
    button("Maju").click();
    await wait(() => root()?.querySelector("#target"), "Forward");
    await pause(250);
    button("Kembali").click();
    await wait(() => root()?.querySelector("a"), "Back again");
    await pause(250);
    control("Pratinjau referensi").click();
    await wait(
      () => panel() && article()?.querySelector("p"),
      "Reference page",
    );
    await pause(180);
    check(
      panel().scrollWidth <= panel().clientWidth + 2 &&
        pane().clientHeight >= 90,
      "Panel overflow " +
        panel().scrollWidth +
        "/" +
        panel().clientWidth +
        " height " +
        pane().clientHeight,
    );
    pane().scrollTop = 150;
    button("Catatan", panel()).click();
    await pause(90);
    button("Bacaan", panel()).click();
    await wait(() => pane().scrollTop === 150, "Tab offset");
    button("Ke", panel()).click();
    await wait(() => pane().scrollTop === 0, "Same-page return to start");
    control("Referensi sebelumnya").click();
    await wait(() => pane().scrollTop === 150, "Scroll offset history");
    const change = async (id) => {
      const select = control("Buku referensi");
      select.value = id;
      select.dispatchEvent(new Event("change", { bubbles: true }));
      await pause(90);
    };
    await change(pdf.id);
    const canvas = await wait(
      () => article()?.querySelector("canvas"),
      "Original PDF",
    );
    check(
      canvas.width * canvas.height <= 3000000 && canvas.width > 100,
      "Preview surface",
    );
    button("Tampilkan teks", panel()).click();
    await wait(
      () => article()?.textContent.includes("ocean"),
      "Reflow without OCR",
    );
    check(!canvas.width && !canvas.height, "Retained canvas");
    control("Referensi sebelumnya").click();
    await wait(
      () => article()?.querySelector("canvas"),
      "Original PDF history",
    );
    control("Referensi berikutnya").click();
    await wait(
      () => article()?.textContent.includes("ocean"),
      "Reflow history",
    );
    await change(other.id);
    (
      await wait(() => button("Coba lagi", panel()), "Retry failed book")
    ).click();
    await wait(() => finishOpen, "Open requested");
    await change(primary.book.id);
    await change(other.id);
    finishOpen();
    await wait(
      () => button("Coba lagi", panel()) && article()?.querySelector("p"),
      "Partial failure",
    );
    check(opens === 2 && !closes, "Reference lease");
    failMarks = false;
    button("Coba lagi", panel()).click();
    await wait(
      () => !control("Sematkan sebagai penanda").disabled,
      "Bookmark retry",
    );
    button("Daftar pustaka", panel()).click();
    await wait(
      () => article()?.querySelector("#target") && pane().scrollTop > 100,
      "Bibliography target",
    );
    const shown = article(),
      scrollTop = pane().scrollTop;
    store.setState((state) => ({
      openTabs: state.openTabs.map((t) => ({
        ...t,
        session: { ...t.session, progress: null },
      })),
    }));
    await pause(140);
    check(
      article() === shown && scrollTop === pane().scrollTop && opens === 2,
      "Main session reset preview",
    );
    const pin = control("Sematkan sebagai penanda");
    pin.click();
    pin.click();
    await pause(210);
    check(pins === 1 && pin.disabled, "Duplicate pin");
    control("Referensi sebelumnya").click();
    await wait(() => control("Nomor bagian").value === "1", "Previous");
    control("Referensi berikutnya").click();
    await wait(
      () => article()?.querySelector("#target") && pane().scrollTop > 100,
      "Next",
    );
    check(store.getState().openTabs[0].currentSection === 0, "Changed primary");
    store.setState({
      openTabs: [
        ...store.getState().openTabs,
        { bookId: other.id, currentSection: 0, session: otherSession },
      ],
    });
    control("Buka di pembaca").click();
    await wait(
      () =>
        store.getState().openTabs.find((t) => t.bookId === other.id)
          ?.pendingJump?.anchor === "target",
      "Lost target",
    );
    await wait(() => !panel(), "Reference remained open");
    check(!closes, "Closed active book");
    // Mount the selected tab and make sure the actual reader consumes its
    // destination even when the initial chapter has a different page count.
    const tabs = store.getState().openTabs;
    store.setState({
      openTabs: [
        tabs.find((t) => t.bookId === other.id),
        ...tabs.filter((t) => t.bookId !== other.id),
      ],
    });
    await wait(
      () => root()?.querySelector("#target"),
      "Reader did not open the linked chapter",
    );
    await wait(
      () =>
        Math.abs(
          document.querySelector(".hr-paginated-viewport")?.scrollLeft ?? 0,
        ) > 100,
      "Reader lost the cross-book anchor",
    );
    const current = store.getState().openTabs[0];
    check(
      !current.pendingJump && current.currentSection === 2,
      "Jump not consumed",
    );
    return "PASS";
  } finally {
    finishNote?.();
    finishOpen?.();
    mock.invoke = original;
  }
}
