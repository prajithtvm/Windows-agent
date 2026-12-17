import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type {
  AiProviderKind,
  ApiKeyStatus,
  AppSettings,
  AvatarInteractionState,
  ChatMessage,
  ChatReplyPayload,
  Conversation,
  PendingConfirmationEvent,
  PrivacyStatus,
  QuickAction,
  ScreenContext,
  UsageSummary,
  VoiceDeviceInfo,
} from "../types/skydesk";

export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") return false;
  const internals = (
    window as unknown as { __TAURI_INTERNALS__?: { invoke?: unknown } }
  ).__TAURI_INTERNALS__;
  return typeof internals?.invoke === "function";
}

async function safeInvoke<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error(
      "SKYDESK desktop backend is not connected (running in a browser tab). Launch the desktop app with `npm run tauri dev`."
    );
  }
  return invoke<T>(cmd, args);
}

export function getWindowRole(): "avatar" | "chat" | "settings" {
  const params = new URLSearchParams(window.location.search);
  const w = params.get("window");
  if (w === "chat" || w === "settings" || w === "avatar") {
    return w;
  }
  if (isTauriRuntime()) {
    try {
      const label = getCurrentWebviewWindow().label;
      if (label === "chat" || label === "settings" || label === "avatar") {
        return label;
      }
    } catch {
      // ignore
    }
  }
  return "chat";
}

export const skydeskApi = {
  getSettings: () => safeInvoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    safeInvoke<AppSettings>("save_settings", { settings }),
  saveAvatarGeometry: (x: number, y: number, size: number) =>
    safeInvoke<void>("save_avatar_geometry", { x, y, size }),
  setAvatarState: (
    interactionState: AvatarInteractionState,
    bubbleText?: string
  ) =>
    safeInvoke<void>("set_avatar_state", {
      interactionState,
      bubbleText: bubbleText ?? null,
    }),
  setMicActive: (active: boolean) => safeInvoke<void>("set_mic_active", { active }),
  getPrivacyStatus: () => safeInvoke<PrivacyStatus>("get_privacy_status"),
  openWindow: (target: "avatar" | "chat" | "settings", tab?: string, mode?: string) =>
    safeInvoke<void>("open_window", {
      target,
      tab: tab ?? null,
      mode: mode ?? null,
    }),
  hideAvatarWindow: () => safeInvoke<void>("hide_avatar_window"),
  handleMenuAction: (action: string) =>
    safeInvoke<void>("handle_menu_action", { action }),
  showNativeContextMenu: () => safeInvoke<void>("show_native_context_menu"),

  listConversations: () => safeInvoke<Conversation[]>("list_conversations"),
  createConversation: (title?: string) =>
    safeInvoke<Conversation>("create_conversation", { title: title ?? null }),
  getMessages: (conversationId: string) =>
    safeInvoke<ChatMessage[]>("get_messages", { conversationId }),
  clearConversation: (conversationId: string) =>
    safeInvoke<void>("clear_conversation", { conversationId }),
  deleteConversation: (conversationId: string) =>
    safeInvoke<void>("delete_conversation", { conversationId }),
  clearAllHistory: () => safeInvoke<void>("clear_all_history"),

  captureScreenContext: () =>
    safeInvoke<ScreenContext>("capture_screen_context"),
  stopGeneration: () => safeInvoke<void>("stop_generation"),
  triggerEmergencyStop: () => safeInvoke<void>("trigger_emergency_stop"),
  resetEmergencyStop: () => safeInvoke<void>("reset_emergency_stop"),
  resolveConfirmation: (taskId: string, approved: boolean) =>
    safeInvoke<void>("resolve_confirmation", { taskId, approved }),
  getPendingConfirmation: () =>
    safeInvoke<PendingConfirmationEvent | null>("get_pending_confirmation"),

  sendMessage: (params: {
    conversationId: string;
    prompt: string;
    sourceMode: string;
    includeScreen: boolean;
    computerControlMode: boolean;
  }) => safeInvoke<ChatReplyPayload>("send_message", params),

  listQuickActions: () => safeInvoke<QuickAction[]>("list_quick_actions"),
  saveQuickAction: (action: QuickAction) =>
    safeInvoke<QuickAction>("save_quick_action", { action }),
  deleteQuickAction: (id: string) => safeInvoke<void>("delete_quick_action", { id }),
  markQuickActionUsed: (id: string) =>
    safeInvoke<void>("mark_quick_action_used", { id }),

  getUsageSummary: () => safeInvoke<UsageSummary>("get_usage_summary"),
  clearResponseCache: () => safeInvoke<void>("clear_response_cache"),

  setApiKey: (provider: AiProviderKind, apiKey: string) =>
    safeInvoke<ApiKeyStatus>("set_api_key", { provider, apiKey }),
  clearApiKey: (provider: AiProviderKind) =>
    safeInvoke<ApiKeyStatus>("clear_api_key", { provider }),
  getApiKeyStatus: (provider: AiProviderKind) =>
    safeInvoke<ApiKeyStatus>("get_api_key_status", { provider }),

  probeLocalLlm: (endpoint: string, backend: string) =>
    safeInvoke<string[]>("probe_local_llm", { endpoint, backend }),
  listSystemVoices: () => safeInvoke<VoiceDeviceInfo[]>("list_system_voices"),
  getCursorPosition: () => safeInvoke<[number, number] | null>("get_cursor_position"),
  speakNativeTts: (text: string, voiceName: string, rate: number) =>
    safeInvoke<void>("speak_native_tts", { text, voiceName, rate }),
  synthesizeSpeechWav: (text: string, voiceName: string, rate: number) =>
    safeInvoke<string>("synthesize_speech_wav", { text, voiceName, rate }),
  stopNativeTts: () => safeInvoke<void>("stop_native_tts"),
  startNativeMicCapture: () => safeInvoke<void>("start_native_mic_capture"),
  stopNativeMicCapture: () => safeInvoke<string>("stop_native_mic_capture"),
  transcribeVoiceAudio: (audioBase64Wav: string) =>
    safeInvoke<string>("transcribe_voice_audio", { audioBase64Wav }),
  importCustomAvatar: (sourcePath: string) =>
    safeInvoke<string>("import_custom_avatar", { sourcePath }),
  saveCustomAvatarPreset: (
    name: string,
    imageDataUrl: string,
    customImageTransform: import("../types/skydesk").CustomImageTransform,
    faceOverlayTransform: import("../types/skydesk").FaceOverlayTransform
  ) =>
    safeInvoke<import("../types/skydesk").SavedCustomAvatar>("save_custom_avatar_preset", {
      name,
      imageDataUrl,
      customImageTransform,
      faceOverlayTransform,
    }),
  listCustomAvatarPresets: () =>
    safeInvoke<import("../types/skydesk").SavedCustomAvatar[]>("list_custom_avatar_presets"),
  deleteCustomAvatarPreset: (id: string) =>
    safeInvoke<void>("delete_custom_avatar_preset", { id }),
};

export async function subscribeEvent<T>(
  eventName: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(eventName, (event) => handler(event.payload));
}

