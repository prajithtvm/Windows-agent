/// <reference types="vite/client" />
import type { AiProviderKind } from "../types/skydesk";

export const DEFAULT_GEMINI_MODEL =
  (import.meta.env.VITE_GEMINI_MODEL as string | undefined)?.trim() ||
  "gemini-3.5-flash-lite";

export const GEMINI_MODEL_PRESETS = [
  { id: "gemini-3.5-flash-lite", label: "Gemini 3.5 Flash-Lite (Recommended)" },
  { id: "gemini-3.1-flash-lite", label: "Gemini 3.1 Flash-Lite" },
  { id: "gemini-3-flash-preview", label: "Gemini 3 Flash Preview" },
  { id: "gemini-3.8-flash", label: "Gemini 3.8 Flash" },
] as const;

export const DEFAULT_MODELS: Record<AiProviderKind, string> = {
  openai: "gpt-4o-mini",
  anthropic: "claude-3-5-haiku-latest",
  gemini: DEFAULT_GEMINI_MODEL,
  openai_compatible: "gpt-4o-mini",
};
