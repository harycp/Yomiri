import { readerAudio, isTauriRuntime, type AudioClip } from "./tauri";
import { isAndroidUserAgent } from "./useIsMobile";

export function androidAudio() {
  return isTauriRuntime() && isAndroidUserAgent();
}

// The Android service owns the queue and sleep deadline. Polling only mirrors it
// in the reader. Rust persists native sentence events. A suspended WebView cannot stall speech.
export class NativeSpeech {
  private token = "";
  private timer?: number;
  private send?: (data: Parameters<typeof readerAudio>[0]) => void;

  get active() {
    return Boolean(this.token);
  }

  control(action: "pause" | "play") {
    if (!this.send) return false;
    this.send({ action, token: this.token });
    return true;
  }

  stop() {
    const token = this.token;
    this.token = "";
    this.send = undefined;
    window.clearTimeout(this.timer);
    if (token) void readerAudio({ action: "stop", token }).catch(() => {});
  }

  update(deadline: number | null, unplug: boolean) {
    this.send?.({
      action: "timer",
      token: this.token,
      deadline: deadline ?? 0,
      unplug,
    });
  }

  play(
    bookId: string,
    chapter: number,
    clips: AudioClip[],
    offset: number,
    index: number,
    rate: number,
    voice: string | null,
    deadline: number | null,
    unplug: boolean,
    progress: (index: number, playing: boolean) => void,
    done: (reason: string) => void,
  ) {
    const token = crypto.randomUUID();
    this.token = token;
    window.clearTimeout(this.timer);
    let previous = "",
      old = -1,
      sequence = 0;
    const count = clips.length;
    const send = async (data: Parameters<typeof readerAudio>[0]) => {
      if (this.token !== token) return;
      window.clearTimeout(this.timer);
      const ticket = ++sequence;
      try {
        const s = await readerAudio(data);
        if (token !== this.token || ticket !== sequence) return;
        if (["stopped", "ended", "sleep", "error"].includes(s.state)) {
          if (
            (s.state === "sleep" || s.state === "ended") &&
            s.index >= 0 &&
            s.index < count
          )
            progress(offset + s.index, false);
          this.token = "";
          this.send = undefined;
          done(s.state);
          return;
        }
        if (
          !["playing", "paused", "loading"].includes(s.state) ||
          !Number.isInteger(s.index) ||
          s.index < 0 ||
          s.index >= count
        )
          throw new Error();
        if (s.index !== old || previous !== s.state) {
          old = s.index;
          previous = s.state;
          progress(offset + s.index, s.state !== "paused");
        }
        if (token === this.token && ticket === sequence)
          this.timer = window.setTimeout(
            () => void send({ action: "status", token }),
            s.state === "paused" ? 900 : 300,
          );
      } catch {
        if (token === this.token && ticket === sequence) {
          this.stop();
          done("error");
        }
      }
    };
    this.send = send;
    void send({
      action: "start",
      token,
      bookId,
      chapter,
      clips,
      offset,
      index: index - offset,
      rate,
      voice: voice ?? "",
      deadline: deadline ?? 0,
      unplug,
    });
  }
}
