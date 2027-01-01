/**
 * Unified 100% free & offline Read Aloud speech controller.
 *
 * Dual-engine strategy:
 * 1. Native OS Speech (Windows WinRT OneCore via Rust IPC -> raw WAV `<audio>`):
 *    Enumerates EVERY modern Windows voice installed through Windows Settings
 *    (including Bahasa Indonesia `Andika`, `David`, `Mark`, `Zira`, and Windows Natural Voices),
 *    avoiding WebView2's legacy SAPI5-only limitation.
 * 2. Browser / WebView `speechSynthesis` fallback (macOS/Linux/browser preview):
 *    Hardened with monotonic `sessionToken`, `40ms` post-cancel flush, anti-GC reference,
 *    and stall watchdog.
 */

import { tr } from "./i18n";
import { listSystemSpeechVoices, synthesizeSystemSpeech } from "./tauri";

export interface FriendlyVoiceOption {
  uri: string;
  name: string;
  lang: string;
  langLabel: string;
  localService: boolean;
  source: "native" | "browser";
}

export type SleepTimerMode = "off" | "15" | "30" | "45" | "60" | "chapter";

const NATIVE_PREFIX = "native:";

export function formatFriendlyLang(lang: string): string {
  const norm = (lang || "").trim().toLowerCase().replace("_", "-");
  if (norm.startsWith("id")) return tr("Bahasa Indonesia");
  if (norm.startsWith("ms")) return tr("Bahasa Melayu");
  if (norm === "en-us") return tr("Inggris (AS)");
  if (norm === "en-gb") return tr("Inggris (UK)");
  if (norm === "en-au") return tr("Inggris (AU)");
  if (norm.startsWith("en")) return tr("Bahasa Inggris");
  if (norm.startsWith("zh-tw") || norm.startsWith("zh-hk"))
    return tr("Mandarin (Tradisional)");
  if (norm.startsWith("zh")) return tr("Mandarin");
  if (norm.startsWith("ja")) return tr("Bahasa Jepang");
  if (norm.startsWith("ko")) return tr("Bahasa Korea");
  if (norm.startsWith("ar")) return tr("Bahasa Arab");
  if (norm.startsWith("fr")) return tr("Bahasa Prancis");
  if (norm.startsWith("de")) return tr("Bahasa Jerman");
  if (norm.startsWith("es")) return tr("Bahasa Spanyol");
  if (norm.startsWith("nl")) return tr("Bahasa Belanda");
  return lang || tr("Lainnya");
}

function langSortRank(lang: string): number {
  const lower = (lang || "").toLowerCase();
  if (lower.startsWith("id")) return 0;
  if (lower.startsWith("ms")) return 1;
  if (lower.startsWith("en")) return 2;
  return 3;
}

function sortVoices(list: FriendlyVoiceOption[]): FriendlyVoiceOption[] {
  return [...list].sort((a, b) => {
    const lr = langSortRank(a.lang) - langSortRank(b.lang);
    if (lr !== 0) return lr;
    if (a.source !== b.source) return a.source === "native" ? -1 : 1;
    if (a.localService !== b.localService) return a.localService ? -1 : 1;
    return a.name.localeCompare(b.name);
  });
}

async function discoverBrowserVoices(): Promise<FriendlyVoiceOption[]> {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    return [];
  }
  const synth = window.speechSynthesis;

  const mapVoices = (list: SpeechSynthesisVoice[]): FriendlyVoiceOption[] =>
    list
      .filter((v) => v.localService)
      .map((v) => {
        const cleanName = v.name
          .replace(/^Microsoft\s+/i, "")
          .replace(/\s+Desktop$/i, "")
          .replace(/\s+Mobile$/i, "")
          .replace(/\s+\(Natural\)/i, "")
          .trim();
        const lang = v.lang || "id-ID";
        return {
          uri: v.voiceURI,
          name: cleanName || v.name,
          lang,
          langLabel: formatFriendlyLang(lang),
          localService: v.localService,
          source: "browser",
        };
      });

  const immediate = synth.getVoices();
  if (immediate.length > 0) {
    return mapVoices(immediate);
  }

  return new Promise<FriendlyVoiceOption[]>((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      synth.removeEventListener("voiceschanged", onChanged);
      window.clearTimeout(timer);
      resolve(mapVoices(synth.getVoices()));
    };
    const onChanged = () => {
      if (synth.getVoices().length > 0) finish();
    };
    synth.addEventListener("voiceschanged", onChanged);
    const timer = window.setTimeout(finish, 1200);
  });
}

export async function discoverLocalVoices(): Promise<FriendlyVoiceOption[]> {
  const [nativeRes, browserVoices] = await Promise.all([
    listSystemSpeechVoices().catch(() => []),
    discoverBrowserVoices().catch(() => []),
  ]);

  const nativeVoices: FriendlyVoiceOption[] = nativeRes.map((v) => ({
    uri: `${NATIVE_PREFIX}${v.id}`,
    name: v.name,
    lang: v.lang,
    langLabel: formatFriendlyLang(v.lang),
    localService: true,
    source: "native",
  }));

  // Deduplicate browser voices already represented by native Windows OneCore voices
  const seenKey = new Set(
    nativeVoices.map(
      (v) =>
        `${v.name.toLowerCase().split(" - ")[0].trim()}|${v.lang.slice(0, 2).toLowerCase()}`,
    ),
  );
  const extraBrowser = browserVoices.filter((v) => {
    const key = `${v.name.toLowerCase().split(" - ")[0].trim()}|${v.lang.slice(0, 2).toLowerCase()}`;
    return !seenKey.has(key);
  });

  return sortVoices([...nativeVoices, ...extraBrowser]);
}

export function hasIndonesianVoice(voices: FriendlyVoiceOption[]): boolean {
  return voices.some((v) => v.lang.toLowerCase().startsWith("id"));
}

export class OfflineSpeechController {
  private sessionToken = 0;
  private activeUtterance: SpeechSynthesisUtterance | null = null;
  private activeAudio: HTMLAudioElement | null = null;
  private activeObjectUrl: string | null = null;
  private flushTimer: number | null = null;
  private watchdogTimer: number | null = null;

  public get isSpeaking(): boolean {
    return this.activeUtterance !== null || this.activeAudio !== null;
  }

  public speakText(params: {
    text: string;
    rate: number;
    voiceUri: string | null;
    langHint: string;
    availableVoices?: FriendlyVoiceOption[];
    onStarted?: () => void;
    onFinished: () => void;
    onError: (reason: string) => void;
  }): number {
    this.stop();
    const token = ++this.sessionToken;
    const clean = params.text.trim();
    if (!clean) {
      this.flushTimer = window.setTimeout(() => {
        if (this.sessionToken === token) params.onFinished();
      }, 10);
      return token;
    }

    // Resolve whether to use native Windows OS speech or browser speechSynthesis
    const resolvedNativeId = this.resolveNativeVoiceId(
      params.voiceUri,
      params.langHint,
      params.availableVoices ?? [],
    );

    if (resolvedNativeId !== null) {
      void this.speakViaNativeOs({
        token,
        text: clean,
        rate: params.rate,
        voiceId: resolvedNativeId || null,
        onStarted: params.onStarted,
        onFinished: params.onFinished,
        onError: params.onError,
      });
      return token;
    }

    this.speakViaBrowser({
      token,
      text: clean,
      rate: params.rate,
      voiceUri:
        params.availableVoices?.length &&
        !params.availableVoices.some((v) => v.uri === params.voiceUri)
          ? null
          : params.voiceUri,
      langHint: params.langHint,
      onStarted: params.onStarted,
      onFinished: params.onFinished,
      onError: params.onError,
    });
    return token;
  }

  private resolveNativeVoiceId(
    voiceUri: string | null,
    langHint: string,
    availableVoices: FriendlyVoiceOption[],
  ): string | null {
    if (
      availableVoices.length &&
      !availableVoices.some((v) => v.uri === voiceUri)
    )
      voiceUri = null;
    if (voiceUri?.startsWith(NATIVE_PREFIX)) {
      return voiceUri.slice(NATIVE_PREFIX.length);
    }
    if (voiceUri) {
      // Explicit browser voice selected
      return null;
    }
    // Auto mode: prefer native OS voices if available on this desktop
    const nativeList = availableVoices.filter((v) => v.source === "native");
    if (nativeList.length === 0) return null;

    const hintPrefix = (langHint || "id").slice(0, 2).toLowerCase();
    if (
      !nativeList.some((v) => v.lang.toLowerCase().startsWith(hintPrefix)) &&
      availableVoices.some(
        (v) =>
          v.source === "browser" &&
          v.localService &&
          v.lang.toLowerCase().startsWith(hintPrefix),
      )
    )
      return null;
    const matched =
      nativeList.find((v) => v.lang.toLowerCase().startsWith(hintPrefix)) ??
      nativeList.find((v) => v.lang.toLowerCase().startsWith("id")) ??
      nativeList[0];
    return matched.uri.slice(NATIVE_PREFIX.length);
  }

  private async speakViaNativeOs(params: {
    token: number;
    text: string;
    rate: number;
    voiceId: string | null;
    onStarted?: () => void;
    onFinished: () => void;
    onError: (reason: string) => void;
  }): Promise<void> {
    const settle = (ok: boolean, message?: string) => {
      if (this.sessionToken !== params.token) return;
      this.sessionToken++;
      this.clearTimers();
      this.cleanupAudio();
      if (ok) params.onFinished();
      else params.onError(message ?? tr("Pembacaan suara terhenti."));
    };
    this.watchdogTimer = window.setTimeout(() => settle(false), 30000);
    try {
      const wavBytes = await synthesizeSystemSpeech(
        params.text,
        params.voiceId,
        Math.max(0.5, Math.min(2.5, params.rate)),
      );
      if (this.sessionToken !== params.token) return;

      const safeBytes = new Uint8Array(wavBytes.byteLength);
      safeBytes.set(wavBytes);
      const blob = new Blob([safeBytes.buffer], { type: "audio/wav" });
      const url = URL.createObjectURL(blob);
      this.activeObjectUrl = url;
      const audio = new Audio(url);
      this.clearTimers();
      const limit = Math.max(
        30000,
        15000 + (params.text.length * 200) / params.rate,
      );
      this.watchdogTimer = window.setTimeout(() => settle(false), limit);

      audio.onended = () => settle(true);
      audio.onerror = () =>
        settle(false, tr("Suara tidak dapat diputar pada kalimat ini."));

      this.activeAudio = audio;

      await audio.play();
      if (this.sessionToken === params.token) params.onStarted?.();
    } catch {
      settle(false, tr("Gagal memulai pembacaan suara."));
    }
  }

  private speakViaBrowser(params: {
    token: number;
    text: string;
    rate: number;
    voiceUri: string | null;
    langHint: string;
    onStarted?: () => void;
    onFinished: () => void;
    onError: (reason: string) => void;
  }): void {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) {
      params.onError(tr("Perangkat ini belum mendukung fitur baca suara."));
      return;
    }

    const synth = window.speechSynthesis;
    // 40ms post-cancel flush prevents Chromium/WebView2 dropping the next speak() call
    this.flushTimer = window.setTimeout(() => {
      if (this.sessionToken !== params.token) return;
      let utt: SpeechSynthesisUtterance;
      let voices: SpeechSynthesisVoice[];
      try {
        utt = new SpeechSynthesisUtterance(params.text);
        voices = synth.getVoices().filter((v) => v.localService);
      } catch {
        params.onError(tr("Gagal memulai pembacaan suara."));
        return;
      }
      utt.rate = Math.max(0.5, Math.min(2.5, params.rate));
      utt.lang = params.langHint || "id-ID";

      const matched = params.voiceUri
        ? voices.find((v) => v.voiceURI === params.voiceUri)
        : (voices.find(
            (v) =>
              v.localService &&
              v.lang
                .toLowerCase()
                .startsWith(utt.lang.slice(0, 2).toLowerCase()),
          ) ??
          voices.find((v) => v.localService) ??
          voices[0]);
      if (!matched) {
        params.onError(tr("Suara lokal tidak tersedia di perangkat ini."));
        return;
      }
      if (matched) {
        utt.voice = matched;
        utt.lang = matched.lang;
      }

      const settle = (ok: boolean, errMsg?: string) => {
        if (this.sessionToken !== params.token) return;
        this.sessionToken++;
        this.clearTimers();
        utt.onend = null;
        utt.onerror = null;
        this.activeUtterance = null;
        if (ok) params.onFinished();
        else params.onError(errMsg ?? tr("Pembacaan suara terhenti."));
      };

      utt.onstart = () => {
        if (this.sessionToken === params.token) params.onStarted?.();
      };
      utt.onend = () => settle(true);
      utt.onerror = () => {
        settle(false, tr("Suara tidak dapat diputar pada kalimat ini."));
      };

      this.activeUtterance = utt;

      const estMs = Math.max(
        16_000,
        Math.round((params.text.length / Math.max(6 * utt.rate, 3)) * 1000) +
          6000,
      );
      this.watchdogTimer = window.setTimeout(() => {
        if (this.sessionToken !== params.token) return;
        try {
          utt.onend = null;
          utt.onerror = null;
          synth.cancel();
        } catch {
          /* ignore */
        }
        settle(false);
      }, estMs);

      try {
        synth.speak(utt);
      } catch {
        settle(false, tr("Gagal memulai pembacaan suara."));
      }
    }, 40);
  }

  public stop(): void {
    this.sessionToken += 1;
    this.clearTimers();
    this.cleanupAudio();
    const owned = this.activeUtterance;
    this.activeUtterance = null;
    if (owned && typeof window !== "undefined" && "speechSynthesis" in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        /* ignore */
      }
    }
  }

  private cleanupAudio(): void {
    if (this.activeAudio) {
      try {
        this.activeAudio.onended = null;
        this.activeAudio.onerror = null;
        this.activeAudio.pause();
        this.activeAudio.src = "";
      } catch {
        /* ignore */
      }
      this.activeAudio = null;
    }
    if (this.activeObjectUrl) {
      try {
        URL.revokeObjectURL(this.activeObjectUrl);
      } catch {
        /* ignore */
      }
      this.activeObjectUrl = null;
    }
  }

  private clearTimers(): void {
    if (this.flushTimer !== null) {
      window.clearTimeout(this.flushTimer);
      this.flushTimer = null;
    }
    if (this.watchdogTimer !== null) {
      window.clearTimeout(this.watchdogTimer);
      this.watchdogTimer = null;
    }
  }
}
