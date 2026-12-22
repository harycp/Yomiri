/**
 * Procedural offline paper page-turn audio synthesizer using Web Audio API.
 *
 * Zero external MP3/WAV files, zero network calls, zero latency.
 * Models the three physical acoustic phases of turning a real matte book sheet:
 * 1. Crisp edge lift/catch (high-mid fibrous transient)
 * 2. Smooth curved paper sweep (bandpass-filtered pink-ish noise arc)
 * 3. Soft landing/settle onto the stack (warm lowpass breath)
 */

class PaperSoundEngine {
  private ctx: AudioContext | null = null;
  private noiseBuffers: AudioBuffer[] = [];
  private lastPlayedAt = 0;

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext })
        .webkitAudioContext;
    if (!AudioCtx) return null;
    if (!this.ctx) {
      try {
        this.ctx = new AudioCtx();
      } catch {
        return null;
      }
    }
    if (this.ctx.state === "suspended") {
      void this.ctx.resume().catch(() => {});
    }
    if (this.noiseBuffers.length === 0) {
      this.noiseBuffers = [
        this.createPaperNoiseBuffer(this.ctx, 0.48, 17),
        this.createPaperNoiseBuffer(this.ctx, 0.48, 73),
        this.createPaperNoiseBuffer(this.ctx, 0.48, 191),
      ];
    }
    return this.ctx;
  }

  /**
   * Generates a soft pink-weighted fibrous noise buffer using a deterministic PRNG
   * combined with a gentle Paul Kellet pink filter so paper sounds organic, never harsh.
   */
  private createPaperNoiseBuffer(
    ctx: AudioContext,
    durationSec: number,
    seed: number,
  ): AudioBuffer {
    const sampleRate = ctx.sampleRate;
    const length = Math.max(1, Math.floor(sampleRate * durationSec));
    const buffer = ctx.createBuffer(1, length, sampleRate);
    const data = buffer.getChannelData(0);

    let s = seed >>> 0;
    const nextRand = () => {
      s = (1664525 * s + 1013904223) >>> 0;
      return (s / 0xffffffff) * 2 - 1;
    };

    let b0 = 0;
    let b1 = 0;
    let b2 = 0;
    let b3 = 0;
    let b4 = 0;
    let b5 = 0;
    let b6 = 0;
    let peak = 0;

    for (let i = 0; i < length; i++) {
      const white = nextRand();
      b0 = 0.99886 * b0 + white * 0.0555179;
      b1 = 0.99332 * b1 + white * 0.0750759;
      b2 = 0.969 * b2 + white * 0.153852;
      b3 = 0.8665 * b3 + white * 0.3104856;
      b4 = 0.55 * b4 + white * 0.5329522;
      b5 = -0.7616 * b5 - white * 0.016898;
      const pink = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.11;
      b6 = white * 0.115926;

      // Subtle paper fiber micro-crackles for realistic tactile grain
      const fiber = Math.abs(white) > 0.985 ? white * 0.24 : 0;
      const val = pink * 0.72 + white * 0.14 + fiber;
      data[i] = val;
      const a = Math.abs(val);
      if (a > peak) peak = a;
    }

    if (peak > 0.0001) {
      const norm = 0.85 / peak;
      for (let i = 0; i < length; i++) {
        data[i] *= norm;
      }
    }
    return buffer;
  }

  public playTurn(options: {
    direction?: "forward" | "backward" | "settle";
    volume?: number;
    intensity?: number;
  }): void {
    const rawVol = options.volume ?? 0.55;
    if (!Number.isFinite(rawVol) || rawVol <= 0.01) return;

    const nowMs = performance.now();
    if (nowMs - this.lastPlayedAt < 95) return;
    this.lastPlayedAt = nowMs;

    const ctx = this.ensureContext();
    if (!ctx || this.noiseBuffers.length === 0) return;

    const dir = options.direction ?? "forward";
    const gainScale =
      Math.max(0, Math.min(1, rawVol)) *
      Math.max(0.25, Math.min(1.2, options.intensity ?? 1));
    const jitter = 0.92 + Math.random() * 0.16;
    const t0 = ctx.currentTime + 0.002;
    const buf =
      this.noiseBuffers[Math.floor(Math.random() * this.noiseBuffers.length)];

    // --- Layer 1: Main curved paper sweep ---
    const sweepSrc = ctx.createBufferSource();
    sweepSrc.buffer = buf;
    sweepSrc.playbackRate.setValueAtTime(
      (dir === "backward" ? 0.94 : dir === "settle" ? 1.15 : 1.02) * jitter,
      t0,
    );

    const sweepBand = ctx.createBiquadFilter();
    sweepBand.type = "bandpass";
    sweepBand.Q.setValueAtTime(dir === "settle" ? 1.4 : 0.85, t0);

    const sweepLow = ctx.createBiquadFilter();
    sweepLow.type = "lowpass";
    sweepLow.frequency.setValueAtTime(4200, t0);

    const sweepGain = ctx.createGain();

    const dur = (dir === "settle" ? 0.16 : 0.34) * jitter;
    if (dir === "settle") {
      sweepBand.frequency.setValueAtTime(1400 * jitter, t0);
      sweepBand.frequency.exponentialRampToValueAtTime(620, t0 + dur);
      sweepGain.gain.setValueAtTime(0.0001, t0);
      sweepGain.gain.linearRampToValueAtTime(0.11 * gainScale, t0 + 0.025);
      sweepGain.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    } else if (dir === "forward") {
      sweepBand.frequency.setValueAtTime(1350 * jitter, t0);
      sweepBand.frequency.exponentialRampToValueAtTime(2450 * jitter, t0 + dur * 0.38);
      sweepBand.frequency.exponentialRampToValueAtTime(760, t0 + dur);
      sweepGain.gain.setValueAtTime(0.0001, t0);
      sweepGain.gain.linearRampToValueAtTime(0.2 * gainScale, t0 + dur * 0.14);
      sweepGain.gain.linearRampToValueAtTime(0.29 * gainScale, t0 + dur * 0.42);
      sweepGain.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    } else {
      sweepBand.frequency.setValueAtTime(1080 * jitter, t0);
      sweepBand.frequency.exponentialRampToValueAtTime(2150 * jitter, t0 + dur * 0.34);
      sweepBand.frequency.exponentialRampToValueAtTime(680, t0 + dur);
      sweepGain.gain.setValueAtTime(0.0001, t0);
      sweepGain.gain.linearRampToValueAtTime(0.18 * gainScale, t0 + dur * 0.16);
      sweepGain.gain.linearRampToValueAtTime(0.26 * gainScale, t0 + dur * 0.45);
      sweepGain.gain.exponentialRampToValueAtTime(0.0001, t0 + dur);
    }

    sweepSrc.connect(sweepBand);
    sweepBand.connect(sweepLow);
    sweepLow.connect(sweepGain);
    sweepGain.connect(ctx.destination);
    sweepSrc.start(t0, Math.random() * 0.04, dur + 0.02);

    // --- Layer 2: Crisp edge lift transient (first ~45ms) ---
    if (dir !== "settle") {
      const liftSrc = ctx.createBufferSource();
      liftSrc.buffer = buf;
      liftSrc.playbackRate.setValueAtTime(1.38 * jitter, t0);

      const liftHp = ctx.createBiquadFilter();
      liftHp.type = "bandpass";
      liftHp.frequency.setValueAtTime(3100 * jitter, t0);
      liftHp.Q.setValueAtTime(1.6, t0);

      const liftGain = ctx.createGain();
      liftGain.gain.setValueAtTime(0.0001, t0);
      liftGain.gain.linearRampToValueAtTime(0.13 * gainScale, t0 + 0.012);
      liftGain.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.068);

      liftSrc.connect(liftHp);
      liftHp.connect(liftGain);
      liftGain.connect(ctx.destination);
      liftSrc.start(t0, 0.08 + Math.random() * 0.08, 0.08);

      // --- Layer 3: Soft paper settle kiss onto page stack ---
      const settleAt = t0 + dur * 0.68;
      const settleSrc = ctx.createBufferSource();
      settleSrc.buffer = buf;
      settleSrc.playbackRate.setValueAtTime(0.72 * jitter, settleAt);

      const settleLp = ctx.createBiquadFilter();
      settleLp.type = "lowpass";
      settleLp.frequency.setValueAtTime(480, settleAt);

      const settleGain = ctx.createGain();
      settleGain.gain.setValueAtTime(0.0001, settleAt);
      settleGain.gain.linearRampToValueAtTime(0.095 * gainScale, settleAt + 0.018);
      settleGain.gain.exponentialRampToValueAtTime(0.0001, settleAt + 0.11);

      settleSrc.connect(settleLp);
      settleLp.connect(settleGain);
      settleGain.connect(ctx.destination);
      settleSrc.start(settleAt, 0.2 + Math.random() * 0.08, 0.13);
    }
  }
}

export const paperSound = new PaperSoundEngine();
