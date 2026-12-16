import type { VoiceDeviceInfo, VoiceSettings } from "../types/skydesk";
import { isTauriRuntime, skydeskApi } from "./tauriBridge";

interface SpeechRecognitionAlternativeLike {
  transcript: string;
}

interface SpeechRecognitionResultLike {
  isFinal: boolean;
  0: SpeechRecognitionAlternativeLike;
}

interface SpeechRecognitionEventLike {
  resultIndex: number;
  results: ArrayLike<SpeechRecognitionResultLike>;
}

interface SpeechRecognitionInstance {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((event: SpeechRecognitionEventLike) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
}

declare global {
  interface Window {
    SpeechRecognition?: new () => SpeechRecognitionInstance;
    webkitSpeechRecognition?: new () => SpeechRecognitionInstance;
  }
}

function encodeWavBase64(chunks: Float32Array[], sampleRate: number): string {
  const totalSamples = chunks.reduce((sum, c) => sum + c.length, 0);
  const ratio = Math.max(1, Math.round(sampleRate / 16000));
  const outLen = Math.floor(totalSamples / ratio);
  const buffer = new ArrayBuffer(44 + outLen * 2);
  const view = new DataView(buffer);

  const writeStr = (offset: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(offset + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + outLen * 2, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, 16000, true);
  view.setUint32(28, 16000 * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, outLen * 2, true);

  let sampleIdx = 0;
  let outOffset = 44;
  for (const chunk of chunks) {
    for (let i = 0; i < chunk.length; i++) {
      if (sampleIdx % ratio === 0 && outOffset + 2 <= buffer.byteLength) {
        const s = Math.max(-1, Math.min(1, chunk[i]));
        view.setInt16(outOffset, s < 0 ? s * 0x8000 : s * 0x7fff, true);
        outOffset += 2;
      }
      sampleIdx++;
    }
  }

  const bytes = new Uint8Array(buffer);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary);
}

export class VoiceAssistantEngine {
  private recognition: SpeechRecognitionInstance | null = null;
  private mediaStream: MediaStream | null = null;
  private audioCtx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private scriptNode: ScriptProcessorNode | null = null;
  private recordedChunks: Float32Array[] = [];
  private usingNativeMic = false;
  private ampRaf: number | null = null;
  private speakInterval: number | null = null;
  private ttsAudioCtx: AudioContext | null = null;
  private ttsSource: AudioBufferSourceNode | null = null;
  private ttsRaf: number | null = null;
  private ttsSessionId = 0;
  private streamState: {
    sessionId: number;
    voice: VoiceSettings;
    buffer: string;
    emittedAny: boolean;
    endedInput: boolean;
    queue: Array<{ text: string; audioPromise: Promise<AudioBuffer | null> }>;
    playing: boolean;
    startedFired: boolean;
    callbacks?: {
      onStart?: () => void;
      onAmplitude?: (level: number, spread?: number) => void;
      onEnd?: () => void;
    };
  } | null = null;
  private isListening = false;
  private keepContinuous = false;
  private activeCallbacks: {
    onInterim: (text: string) => void;
    onFinal: (text: string) => void;
    onAmplitude: (level: number) => void;
    onError: (msg: string) => void;
    onStateChange: (listening: boolean) => void;
  } | null = null;

  public async enumerateDevices(): Promise<{
    microphones: VoiceDeviceInfo[];
    speakers: VoiceDeviceInfo[];
  }> {
    if (!navigator.mediaDevices?.enumerateDevices) {
      return {
        microphones: [{ id: "default", name: "System Default Microphone", isDefault: true }],
        speakers: [{ id: "default", name: "System Default Speaker", isDefault: true }],
      };
    }
    try {
      const devices = await navigator.mediaDevices.enumerateDevices();
      const mics: VoiceDeviceInfo[] = devices
        .filter((d) => d.kind === "audioinput")
        .map((d, idx) => ({
          id: d.deviceId || `mic-${idx}`,
          name: d.label || `Microphone ${idx + 1}`,
          isDefault: d.deviceId === "default" || idx === 0,
        }));
      const spks: VoiceDeviceInfo[] = devices
        .filter((d) => d.kind === "audiooutput")
        .map((d, idx) => ({
          id: d.deviceId || `spk-${idx}`,
          name: d.label || `Speaker ${idx + 1}`,
          isDefault: d.deviceId === "default" || idx === 0,
        }));
      return {
        microphones: mics.length
          ? mics
          : [{ id: "default", name: "System Default Microphone", isDefault: true }],
        speakers: spks.length
          ? spks
          : [{ id: "default", name: "System Default Speaker", isDefault: true }],
      };
    } catch {
      return {
        microphones: [{ id: "default", name: "System Default Microphone", isDefault: true }],
        speakers: [{ id: "default", name: "System Default Speaker", isDefault: true }],
      };
    }
  }

  public isRecognitionSupported(): boolean {
    return Boolean(window.SpeechRecognition || window.webkitSpeechRecognition);
  }

  public async startListening(
    voice: VoiceSettings,
    callbacks: {
      onInterim: (text: string) => void;
      onFinal: (text: string) => void;
      onAmplitude: (level: number) => void;
      onError: (msg: string) => void;
      onStateChange: (listening: boolean) => void;
    }
  ): Promise<void> {
    if (this.isListening) return;

    this.interruptSpeech();
    this.isListening = true;
    this.keepContinuous = voice.continuousListening && !voice.pushToTalk;
    this.activeCallbacks = callbacks;
    this.recordedChunks = [];
    this.usingNativeMic = false;
    callbacks.onStateChange(true);

    const hasSpeechRec = this.isRecognitionSupported();

    // Capture microphone stream for real-time RMS amplitude (and WAV fallback when Web SpeechRecognition is absent)
    if (navigator.mediaDevices?.getUserMedia) {
      try {
        const audioConstraint: MediaTrackConstraints | boolean =
          voice.microphoneId && voice.microphoneId !== "default"
            ? { deviceId: { exact: voice.microphoneId } }
            : true;
        this.mediaStream = await navigator.mediaDevices.getUserMedia({
          audio: audioConstraint,
          video: false,
        });
        this.audioCtx = new AudioContext();
        const src = this.audioCtx.createMediaStreamSource(this.mediaStream);
        this.analyser = this.audioCtx.createAnalyser();
        this.analyser.fftSize = 256;
        src.connect(this.analyser);

        if (!hasSpeechRec) {
          this.scriptNode = this.audioCtx.createScriptProcessor(4096, 1, 1);
          this.scriptNode.onaudioprocess = (ev) => {
            if (!this.isListening) return;
            const channel = ev.inputBuffer.getChannelData(0);
            this.recordedChunks.push(new Float32Array(channel));
          };
          src.connect(this.scriptNode);
          this.scriptNode.connect(this.audioCtx.destination);
          callbacks.onInterim("Listening… click mic again to send");
        }

        const data = new Uint8Array(this.analyser.frequencyBinCount);
        const tick = () => {
          if (!this.isListening || !this.analyser) return;
          this.analyser.getByteTimeDomainData(data);
          let sum = 0;
          for (let i = 0; i < data.length; i++) {
            const norm = (data[i] - 128) / 128;
            sum += norm * norm;
          }
          const rms = Math.sqrt(sum / data.length);
          callbacks.onAmplitude(Math.min(1, rms * 5.2));
          this.ampRaf = requestAnimationFrame(tick);
        };
        this.ampRaf = requestAnimationFrame(tick);
      } catch {
        // Fallback to native backend mic recorder (arecord on Linux) if WebView denies getUserMedia
        if (!hasSpeechRec && isTauriRuntime()) {
          try {
            await skydeskApi.startNativeMicCapture();
            this.usingNativeMic = true;
            callbacks.onInterim("Recording via system mic… click mic again to send");
            return;
          } catch (err) {
            callbacks.onError(String(err));
            this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
            return;
          }
        }
      }
    } else if (!hasSpeechRec && isTauriRuntime()) {
      try {
        await skydeskApi.startNativeMicCapture();
        this.usingNativeMic = true;
        callbacks.onInterim("Recording via system mic… click mic again to send");
        return;
      } catch (err) {
        callbacks.onError(String(err));
        this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
        return;
      }
    }

    if (!hasSpeechRec) {
      // Recording via Web Audio WAV buffer until user stops
      return;
    }

    const Ctor = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (!Ctor) return;

    const rec = new Ctor();
    rec.continuous = this.keepContinuous;
    rec.interimResults = true;
    rec.lang = voice.language || "en-US";

    rec.onresult = (event) => {
      let interim = "";
      let finalChunk = "";
      for (let i = event.resultIndex; i < event.results.length; i++) {
        const res = event.results[i];
        const txt = res[0]?.transcript ?? "";
        if (res.isFinal) {
          finalChunk += txt;
        } else {
          interim += txt;
        }
      }
      if (interim.trim()) {
        callbacks.onInterim(interim.trim());
      }
      if (finalChunk.trim()) {
        callbacks.onFinal(finalChunk.trim());
        if (!this.keepContinuous) {
          this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
        }
      }
    };

    rec.onerror = (ev) => {
      if (ev.error !== "aborted" && ev.error !== "no-speech") {
        callbacks.onError(`Voice recognition error: ${ev.error}`);
      }
      if (!this.keepContinuous) {
        this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
      }
    };

    rec.onend = () => {
      if (this.isListening && this.keepContinuous) {
        try {
          rec.start();
          return;
        } catch {
          // fall through
        }
      }
      this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
    };

    this.recognition = rec;
    try {
      rec.start();
    } catch (err) {
      callbacks.onError(`Could not start speech recognition: ${String(err)}`);
      this.cleanupAudioOnly(callbacks.onStateChange, callbacks.onAmplitude);
    }
  }

  private cleanupAudioOnly(
    onStateChange?: (listening: boolean) => void,
    onAmplitude?: (level: number) => void
  ): void {
    this.isListening = false;
    this.keepContinuous = false;
    if (this.ampRaf !== null) {
      cancelAnimationFrame(this.ampRaf);
      this.ampRaf = null;
    }
    if (this.recognition) {
      try {
        this.recognition.onend = null;
        this.recognition.stop();
      } catch {
        // ignore
      }
      this.recognition = null;
    }
    if (this.scriptNode) {
      try {
        this.scriptNode.disconnect();
      } catch {
        // ignore
      }
      this.scriptNode = null;
    }
    if (this.mediaStream) {
      this.mediaStream.getTracks().forEach((t) => t.stop());
      this.mediaStream = null;
    }
    if (this.audioCtx) {
      this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
    this.analyser = null;
    onAmplitude?.(0);
    onStateChange?.(false);
  }

  public async stopListening(
    onStateChange?: (listening: boolean) => void,
    onAmplitude?: (level: number) => void
  ): Promise<void> {
    const callbacks = this.activeCallbacks;
    const sampleRate = this.audioCtx?.sampleRate ?? 48000;
    const wasNativeMic = this.usingNativeMic;
    const captured = [...this.recordedChunks];
    this.recordedChunks = [];
    this.usingNativeMic = false;

    this.cleanupAudioOnly(onStateChange, onAmplitude);

    if (!this.isRecognitionSupported() && isTauriRuntime() && callbacks) {
      try {
        let wavB64 = "";
        if (wasNativeMic) {
          callbacks.onInterim("Transcribing audio…");
          wavB64 = await skydeskApi.stopNativeMicCapture();
        } else if (captured.length > 0) {
          callbacks.onInterim("Transcribing audio…");
          wavB64 = encodeWavBase64(captured, sampleRate);
        }
        if (wavB64) {
          const transcript = await skydeskApi.transcribeVoiceAudio(wavB64);
          callbacks.onInterim("");
          if (transcript.trim()) {
            callbacks.onFinal(transcript.trim());
          } else {
            callbacks.onError("No speech detected in microphone clip.");
          }
        }
      } catch (err) {
        callbacks.onInterim("");
        callbacks.onError(String(err));
      }
    }
  }

  private normalizeSpeechText(text: string): string {
    return text
      .replace(/```[\s\S]*?```/g, " code snippet ")
      .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .replace(/https?:\/\/(?:www\.)?([^/\s]+)[^\s]*/g, "$1")
      .replace(/[*`#_~>]+/g, " ")
      .replace(/\s*->\s*|\s*→\s*/g, " to ")
      .replace(/\s+/g, " ")
      .trim();
  }

  private buildSpeechEnvelope(text: string): number[] {
    const env: number[] = [];
    for (const ch of text.toLowerCase()) {
      if (/[aeiouy]/.test(ch)) {
        env.push(0.85, 0.65);
      } else if (/[a-z0-9]/.test(ch)) {
        env.push(0.42);
      } else if (ch === "," || ch === ";" || ch === ":") {
        env.push(0.08, 0.05);
      } else if (ch === "." || ch === "!" || ch === "?") {
        env.push(0.05, 0.02, 0.02);
      } else {
        env.push(0.12);
      }
    }
    return env.length ? env : [0.4, 0.7, 0.3];
  }

  private async fetchAndDecodeTts(
    clean: string,
    voice: VoiceSettings,
    ctx: AudioContext
  ): Promise<AudioBuffer | null> {
    try {
      const wavB64 = await skydeskApi.synthesizeSpeechWav(
        clean,
        voice.voiceName,
        voice.speechRate
      );
      const binary = atob(wavB64);
      const bytes = new Uint8Array(binary.length);
      for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
      return await ctx.decodeAudioData(bytes.buffer.slice(0));
    } catch {
      return null;
    }
  }

  private async ensureTtsAudioContext(): Promise<AudioContext> {
    if (!this.ttsAudioCtx || this.ttsAudioCtx.state === "closed") {
      this.ttsAudioCtx = new AudioContext();
    }
    if (this.ttsAudioCtx.state === "suspended") {
      await this.ttsAudioCtx.resume();
    }
    return this.ttsAudioCtx;
  }

  private playBufferWithLipSync(
    ctx: AudioContext,
    audioBuf: AudioBuffer,
    session: number,
    speechRate: number,
    callbacks?: {
      onStart?: () => void;
      onAmplitude?: (level: number, spread?: number) => void;
      onEnd?: () => void;
    },
    fireStart = true
  ): Promise<void> {
    return new Promise((resolve) => {
      if (session !== this.ttsSessionId) {
        resolve();
        return;
      }

      const source = ctx.createBufferSource();
      source.buffer = audioBuf;
      source.playbackRate.value = Math.min(1.6, Math.max(0.7, speechRate || 1.0));
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 512;
      analyser.smoothingTimeConstant = 0.25;
      source.connect(analyser);
      analyser.connect(ctx.destination);

      this.ttsSource = source;
      const freqData = new Uint8Array(analyser.frequencyBinCount);
      const binHz = ctx.sampleRate / analyser.fftSize;
      const lowStart = Math.max(1, Math.floor(120 / binHz));
      const lowEnd = Math.max(lowStart + 1, Math.floor(950 / binHz));
      const midEnd = Math.max(lowEnd + 1, Math.floor(3400 / binHz));

      let smoothedAmp = 0;
      let smoothedSpread = 0.5;
      let adaptivePeak = 68;
      let lastEmitAt = 0;

      if (fireStart) {
        callbacks?.onStart?.();
      }
      const tick = (now: number) => {
        if (session !== this.ttsSessionId || !this.ttsSource) return;
        analyser.getByteFrequencyData(freqData);

        let lowSum = 0;
        for (let i = lowStart; i < lowEnd && i < freqData.length; i++) {
          lowSum += freqData[i];
        }
        const lowAvg = lowSum / Math.max(1, lowEnd - lowStart);

        let midSum = 0;
        for (let i = lowEnd; i < midEnd && i < freqData.length; i++) {
          midSum += freqData[i];
        }
        const midAvg = midSum / Math.max(1, midEnd - lowEnd);

        const speechEnergy = lowAvg * 0.55 + midAvg * 0.45;
        adaptivePeak = Math.max(48, adaptivePeak * 0.994, speechEnergy * 1.08);

        const rawNorm = Math.max(0, (speechEnergy - 8) / Math.max(28, adaptivePeak - 8));
        const compressed = Math.min(1, Math.pow(Math.min(1, rawNorm), 0.72));

        const coeff = compressed > smoothedAmp ? 0.58 : 0.28;
        smoothedAmp = smoothedAmp + (compressed - smoothedAmp) * coeff;

        const targetSpread =
          lowAvg + midAvg > 12 ? Math.min(1, Math.max(0.1, (midAvg / (lowAvg + midAvg + 1)) * 1.45)) : 0.5;
        smoothedSpread = smoothedSpread + (targetSpread - smoothedSpread) * 0.35;

        if (now - lastEmitAt >= 24) {
          lastEmitAt = now;
          callbacks?.onAmplitude?.(
            smoothedAmp < 0.03 ? 0 : Math.min(1, smoothedAmp),
            smoothedSpread
          );
        }
        this.ttsRaf = requestAnimationFrame(tick);
      };
      this.ttsRaf = requestAnimationFrame(tick);

      source.onended = () => {
        if (this.ttsRaf !== null) {
          cancelAnimationFrame(this.ttsRaf);
          this.ttsRaf = null;
        }
        if (this.ttsSource === source) {
          this.ttsSource = null;
        }
        if (session === this.ttsSessionId) {
          callbacks?.onAmplitude?.(0, 0.5);
          callbacks?.onEnd?.();
        }
        resolve();
      };
      source.start(0);
    });
  }

  public beginStreamSpeech(
    voice: VoiceSettings,
    callbacks?: {
      onStart?: () => void;
      onAmplitude?: (level: number, spread?: number) => void;
      onEnd?: () => void;
    }
  ): void {
    this.interruptSpeech();
    if (!isTauriRuntime() || (voice.preferNeuralTts === false && !voice.preferWindowsTts)) {
      this.streamState = null;
      return;
    }
    const sessionId = ++this.ttsSessionId;
    this.streamState = {
      sessionId,
      voice,
      buffer: "",
      emittedAny: false,
      endedInput: false,
      queue: [],
      playing: false,
      startedFired: false,
      callbacks,
    };
  }

  public pushStreamDelta(delta: string): void {
    const st = this.streamState;
    if (!st || st.sessionId !== this.ttsSessionId || st.endedInput) return;
    st.buffer += delta;

    // Extract complete sentences/clauses immediately while streaming continues
    for (;;) {
      const m = st.buffer.match(/[\s\S]*?(?:[.!?](?=\s|$)|[\n]+)(?:\s|$)/);
      if (!m || m[0].trim().length < 16) break;
      const chunkRaw = m[0];
      st.buffer = st.buffer.slice(chunkRaw.length);
      const clean = this.normalizeSpeechText(chunkRaw);
      if (clean) {
        this.enqueueStreamSentence(st, clean);
      }
    }
  }

  public finishStreamSpeech(finalFullText: string): void {
    const st = this.streamState;
    if (!st || st.sessionId !== this.ttsSessionId) {
      // Non-streaming fallback path (e.g. Level 1 / non-Tauri)
      if (finalFullText.trim()) {
        this.speak(finalFullText, st?.voice ?? ({} as VoiceSettings), st?.callbacks);
      }
      return;
    }

    st.endedInput = true;
    if (!st.emittedAny) {
      // No stream deltas arrived (e.g. cached response or Level 1/Computer Control): speak full reply cleanly
      const clean = this.normalizeSpeechText(finalFullText);
      if (!clean) {
        st.callbacks?.onEnd?.();
        this.streamState = null;
        return;
      }
      this.enqueueStreamSentence(st, clean);
    } else if (st.buffer.trim()) {
      const clean = this.normalizeSpeechText(st.buffer);
      st.buffer = "";
      if (clean) {
        this.enqueueStreamSentence(st, clean);
      }
    }

    if (!st.playing && st.queue.length === 0) {
      st.callbacks?.onEnd?.();
      this.streamState = null;
    }
  }

  private enqueueStreamSentence(
    st: NonNullable<VoiceAssistantEngine["streamState"]>,
    cleanSentence: string
  ): void {
    st.emittedAny = true;
    const ctxPromise = this.ensureTtsAudioContext();
    const audioPromise = ctxPromise.then((ctx) =>
      this.fetchAndDecodeTts(cleanSentence, st.voice, ctx)
    );
    st.queue.push({ text: cleanSentence, audioPromise });
    if (!st.playing) {
      this.drainStreamQueue(st);
    }
  }

  private async drainStreamQueue(
    st: NonNullable<VoiceAssistantEngine["streamState"]>
  ): Promise<void> {
    st.playing = true;
    try {
      const ctx = await this.ensureTtsAudioContext();
      while (st.sessionId === this.ttsSessionId && st.queue.length > 0) {
        const item = st.queue.shift()!;
        const buf = await item.audioPromise;
        if (st.sessionId !== this.ttsSessionId) return;

        if (!st.startedFired) {
          st.startedFired = true;
          st.callbacks?.onStart?.();
        }

        if (buf) {
          await this.playBufferWithLipSync(
            ctx,
            buf,
            st.sessionId,
            st.voice.speechRate,
            {
              onAmplitude: st.callbacks?.onAmplitude,
            },
            false
          );
        } else {
          // Offline fallback for this sentence if neural audio decode failed
          await skydeskApi.speakNativeTts(item.text, st.voice.voiceName, st.voice.speechRate).catch(() => {});
        }
      }
    } finally {
      st.playing = false;
      if (st.endedInput && st.queue.length === 0 && st.sessionId === this.ttsSessionId) {
        st.callbacks?.onAmplitude?.(0, 0.5);
        st.callbacks?.onEnd?.();
        this.streamState = null;
      }
    }
  }

  private async runNativeTts(
    clean: string,
    voice: VoiceSettings,
    callbacks?: {
      onStart?: () => void;
      onAmplitude?: (level: number, spread?: number) => void;
      onEnd?: () => void;
    }
  ): Promise<void> {
    const session = ++this.ttsSessionId;

    // 1) Try synthesized WAV via Web Audio AnalyserNode for spectral syllable & formant lip sync
    try {
      const ctx = await this.ensureTtsAudioContext();
      const audioBuf = await this.fetchAndDecodeTts(clean, voice, ctx);
      if (audioBuf && session === this.ttsSessionId) {
        await this.playBufferWithLipSync(
          ctx,
          audioBuf,
          session,
          voice.speechRate,
          callbacks,
          true
        );
        return;
      }
    } catch {
      // Fall back to direct backend audio playback (aplay on Linux / SAPI on Windows)
    }

    if (session !== this.ttsSessionId) return;

    const envelope = this.buildSpeechEnvelope(clean);
    let idx = 0;
    const stepMs = Math.max(38, Math.round(58 / Math.max(0.5, voice.speechRate || 1)));
    callbacks?.onStart?.();
    this.speakInterval = window.setInterval(() => {
      const base = envelope[idx % envelope.length];
      const jitter = (Math.random() - 0.5) * 0.12;
      callbacks?.onAmplitude?.(Math.max(0.04, Math.min(1, base + jitter)), 0.52);
      idx++;
    }, stepMs);

    skydeskApi
      .speakNativeTts(clean, voice.voiceName, voice.speechRate)
      .catch(() => {})
      .finally(() => {
        if (this.speakInterval !== null) {
          clearInterval(this.speakInterval);
          this.speakInterval = null;
        }
        if (session === this.ttsSessionId) {
          callbacks?.onAmplitude?.(0, 0.5);
          callbacks?.onEnd?.();
        }
      });
  }

  public speak(
    text: string,
    voice: VoiceSettings,
    callbacks?: {
      onStart?: () => void;
      onAmplitude?: (level: number, spread?: number) => void;
      onEnd?: () => void;
    }
  ): void {
    this.interruptSpeech();
    const clean = this.normalizeSpeechText(text);
    if (!clean) {
      callbacks?.onEnd?.();
      return;
    }

    // Prioritize Gemini Neural TTS (first priority) and native OS fallback inside Tauri
    if (isTauriRuntime() && (voice.preferNeuralTts !== false || voice.preferWindowsTts)) {
      this.runNativeTts(clean, voice, callbacks);
      return;
    }

    const webVoices =
      "speechSynthesis" in window ? window.speechSynthesis.getVoices() : [];

    // Use native OS TTS (Speech Dispatcher on Linux / SAPI on Windows) if Web Speech has no voices
    if (!("speechSynthesis" in window) || webVoices.length === 0) {
      if (isTauriRuntime()) {
        this.runNativeTts(clean, voice, callbacks);
      } else {
        callbacks?.onEnd?.();
      }
      return;
    }

    const utter = new SpeechSynthesisUtterance(clean);
    utter.lang = voice.language || "en-US";
    utter.rate = Math.min(2, Math.max(0.5, voice.speechRate || 1.0));
    if (voice.voiceName && voice.voiceName !== "default") {
      const match = webVoices.find((v) => v.name === voice.voiceName);
      if (match) utter.voice = match;
    }

    let started = false;
    let pulsePhase = 0;

    // Watchdog: if WebKitGTK speechSynthesis silently hangs without firing onstart, fall back to native OS TTS
    const watchdog = window.setTimeout(() => {
      if (!started && isTauriRuntime()) {
        window.speechSynthesis.cancel();
        this.runNativeTts(clean, voice, callbacks);
      }
    }, 550);

    utter.onstart = () => {
      started = true;
      clearTimeout(watchdog);
      callbacks?.onStart?.();
      this.speakInterval = window.setInterval(() => {
        pulsePhase += 0.55;
        const amp = 0.25 + Math.abs(Math.sin(pulsePhase)) * 0.65;
        callbacks?.onAmplitude?.(amp);
      }, 70);
    };
    utter.onboundary = () => {
      callbacks?.onAmplitude?.(0.85);
    };
    utter.onend = () => {
      clearTimeout(watchdog);
      if (this.speakInterval !== null) {
        clearInterval(this.speakInterval);
        this.speakInterval = null;
      }
      callbacks?.onAmplitude?.(0);
      callbacks?.onEnd?.();
    };
    utter.onerror = () => {
      clearTimeout(watchdog);
      if (this.speakInterval !== null) {
        clearInterval(this.speakInterval);
        this.speakInterval = null;
      }
      if (!started && isTauriRuntime()) {
        this.runNativeTts(clean, voice, callbacks);
      } else {
        callbacks?.onAmplitude?.(0);
        callbacks?.onEnd?.();
      }
    };
    window.speechSynthesis.speak(utter);
  }

  public interruptSpeech(): void {
    this.ttsSessionId++;
    this.streamState = null;
    if (this.ttsRaf !== null) {
      cancelAnimationFrame(this.ttsRaf);
      this.ttsRaf = null;
    }
    if (this.ttsSource) {
      try {
        this.ttsSource.stop();
      } catch {
        // ignore
      }
      this.ttsSource = null;
    }
    if (this.ttsAudioCtx) {
      this.ttsAudioCtx.close().catch(() => {});
      this.ttsAudioCtx = null;
    }
    if (this.speakInterval !== null) {
      clearInterval(this.speakInterval);
      this.speakInterval = null;
    }
    if ("speechSynthesis" in window) {
      window.speechSynthesis.cancel();
    }
    if (isTauriRuntime()) {
      skydeskApi.stopNativeTts().catch(() => {});
    }
  }
}

export const voiceEngine = new VoiceAssistantEngine();
