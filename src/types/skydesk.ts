export type AvatarInteractionState =
  | "idle"
  | "listening"
  | "thinking"
  | "speaking"
  | "error"
  | "paused";

export interface LipSyncFrame {
  amp: number;
  spread: number;
}

export type AvatarExpression =
  | "neutral"
  | "happy"
  | "excited"
  | "curious"
  | "surprised"
  | "focused"
  | "sleepy"
  | "concerned"
  | "sad"
  | "wink";

export type AiProviderKind =
  | "openai"
  | "anthropic"
  | "gemini"
  | "openai_compatible";

export type ExecutionPreference =
  | "hybrid_cost_saver"
  | "prefer_local"
  | "cloud_priority";

export interface ShortcutSettings {
  toggleChat: string;
  pushToTalk: string;
  askScreen: string;
  emergencyStop: string;
  toggleAvatar: string;
}

export interface CustomImageTransform {
  offsetX: number;
  offsetY: number;
  scale: number;
  rotate: number;
  fitMode: "contain" | "cover";
  frameMode: "free" | "circle";
}

export interface FaceOverlayTransform {
  visible: boolean;
  offsetX: number;
  offsetY: number;
  scale: number;
  scaleX: number;
  scaleY: number;
  rotate: number;
  featureColor: string;
  showCheeks: boolean;
}

export const DEFAULT_CUSTOM_IMAGE_TRANSFORM: CustomImageTransform = {
  offsetX: 0,
  offsetY: 0,
  scale: 1,
  rotate: 0,
  fitMode: "contain",
  frameMode: "free",
};

export const DEFAULT_FACE_OVERLAY_TRANSFORM: FaceOverlayTransform = {
  visible: true,
  offsetX: 0,
  offsetY: 0,
  scale: 1,
  scaleX: 1,
  scaleY: 1,
  rotate: 0,
  featureColor: "#0f172a",
  showCheeks: false,
};

export interface SavedCustomAvatar {
  id: string;
  name: string;
  imagePath: string;
  imageDataUrl: string;
  customImageTransform: CustomImageTransform;
  faceOverlayTransform: FaceOverlayTransform;
  createdAt: string;
}

export interface AvatarSettings {
  preset: string;
  size: number;
  animationSpeed: number;
  showSpeechBubble: boolean;
  idleAnimation: boolean;
  customAvatarPath: string | null;
  customImageTransform?: CustomImageTransform;
  faceOverlayTransform?: FaceOverlayTransform;
  posX: number | null;
  posY: number | null;
}

export interface VoiceSettings {
  microphoneId: string;
  speakerId: string;
  voiceName: string;
  language: string;
  speechRate: number;
  pushToTalk: boolean;
  continuousListening: boolean;
  preferWindowsTts: boolean;
  preferWindowsStt: boolean;
  cloudTtsEnabled: boolean;
  preferNeuralTts?: boolean;
  neuralVoiceName?: string;
}

export interface AiSettings {
  provider: AiProviderKind;
  model: string;
  baseUrl: string;
  localEnabled: boolean;
  localBackend: string;
  localEndpoint: string;
  localModel: string;
  localCpuThreads: number;
  localMemoryLimitMb: number;
  dailyTokenLimit: number;
  maxResponseTokens: number;
  executionPreference: ExecutionPreference;
  cacheEnabled: boolean;
  cacheTtlSeconds: number;
}

export interface ControlSettings {
  allowMouse: boolean;
  allowKeyboard: boolean;
  allowScreenshot: boolean;
  confirmSensitiveActions: boolean;
  allowedApps: string[];
  blockedApps: string[];
  maxAutomationSteps: number;
  usePlaywrightForBrowser: boolean;
  backgroundMode?: boolean;
  privateCaptureMode?: boolean;
  privateCaptureApps?: string[];
  dryRunMode?: boolean;
}

export interface PrivacySettings {
  storeConversationsLocally: boolean;
  disableCloudProcessing: boolean;
}

export interface AppSettings {
  startWithWindows: boolean;
  launchMinimized: boolean;
  showFloatingAvatar: boolean;
  alwaysOnTop: boolean;
  rememberAvatarPosition: boolean;
  language: string;
  theme: "system" | "light" | "dark";
  lightweightMode: boolean;
  assistantPaused: boolean;
  avatar: AvatarSettings;
  voice: VoiceSettings;
  ai: AiSettings;
  control: ControlSettings;
  privacy: PrivacySettings;
  shortcuts: ShortcutSettings;
}

export interface Conversation {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  messageCount: number;
}

export interface ChatMessage {
  id: string;
  conversationId: string;
  role: "user" | "assistant" | "system";
  content: string;
  timestamp: string;
  sourceMode: string;
  executionTier: string | null;
  tokensUsed: number;
  hasScreenshot: boolean;
}

export interface QuickAction {
  id: string;
  name: string;
  description: string;
  commandPrompt: string;
  actionType: string;
  icon: string;
  pinned: boolean;
  usageCount: number;
}

export interface UsageSummary {
  totalRequests: number;
  level1LocalRequests: number;
  level2LocalLlmRequests: number;
  level3CloudRequests: number;
  cachedRequests: number;
  estimatedTokensToday: number;
  estimatedTokensTotal: number;
  dailyTokenLimit: number;
}

export interface PrivacyStatus {
  micActive: boolean;
  screenCaptureActive: boolean;
  emergencyStopEngaged: boolean;
  cloudDisabled: boolean;
  assistantPaused: boolean;
}

export interface ApiKeyStatus {
  provider: AiProviderKind;
  configured: boolean;
  maskedPreview: string | null;
  storageBackend: string;
}

export interface VoiceDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface ScreenContext {
  capturedAt: string;
  width: number;
  height: number;
  monitorX: number;
  monitorY: number;
  imageWidth: number;
  imageHeight: number;
  activeWindow: {
    title: string;
    processName: string;
    x: number;
    y: number;
    width: number;
    height: number;
    isForeground: boolean;
  } | null;
  visibleWindows: Array<{ title: string }>;
  uiElements: Array<{ name: string; controlType: string }>;
  imageBase64Jpeg: string;
}

export interface ComputerUseStepEvent {
  taskId: string;
  stepIndex: number;
  phase: string;
  summary: string;
  detail: string | null;
  requiresConfirmation: boolean;
  confirmationReason: string | null;
}

export interface PendingConfirmationEvent {
  taskId: string;
  actionKind: string;
  summary: string;
  detail: string | null;
}

export interface ChatReplyPayload {
  conversationId: string;
  userMessage: ChatMessage;
  assistantMessage: ChatMessage;
  spokenSummary: string;
  executionTier: string;
}

