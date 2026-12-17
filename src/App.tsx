import React, { useEffect, useState } from "react";
import type { AppSettings } from "./types/skydesk";
import {
  getWindowRole,
  isTauriRuntime,
  skydeskApi,
  subscribeEvent,
} from "./services/tauriBridge";
import { AvatarWindow } from "./components/AvatarWindow";
import { ChatWindow } from "./components/ChatWindow";
import { SettingsWindow } from "./components/SettingsWindow";

const DEFAULT_SETTINGS: AppSettings = {
  startWithWindows: false,
  launchMinimized: false,
  showFloatingAvatar: true,
  alwaysOnTop: true,
  rememberAvatarPosition: true,
  language: "en-US",
  theme: "system",
  lightweightMode: false,
  assistantPaused: false,
  avatar: {
    preset: "orbital",
    size: 200,
    animationSpeed: 1,
    showSpeechBubble: true,
    idleAnimation: true,
    customAvatarPath: null,
    posX: null,
    posY: null,
  },
  voice: {
    microphoneId: "default",
    speakerId: "default",
    voiceName: "default",
    language: "en-US",
    speechRate: 1,
    pushToTalk: true,
    continuousListening: false,
    preferWindowsTts: true,
    preferWindowsStt: true,
    cloudTtsEnabled: true,
    preferNeuralTts: true,
    neuralVoiceName: "Aoede",
  },
  ai: {
    provider: "openai",
    model: "gpt-4o-mini",
    baseUrl: "https://api.openai.com/v1",
    localEnabled: false,
    localBackend: "ollama",
    localEndpoint: "http://127.0.0.1:11434",
    localModel: "qwen2.5:3b",
    localCpuThreads: 4,
    localMemoryLimitMb: 2048,
    dailyTokenLimit: 200000,
    maxResponseTokens: 1024,
    executionPreference: "hybrid_cost_saver",
    cacheEnabled: true,
    cacheTtlSeconds: 3600,
  },
  control: {
    allowMouse: true,
    allowKeyboard: true,
    allowScreenshot: true,
    confirmSensitiveActions: true,
    allowedApps: ["chrome", "msedge", "firefox", "code", "explorer", "notepad", "calc"],
    blockedApps: ["regedit", "powershell", "cmd", "diskpart"],
    maxAutomationSteps: 12,
    usePlaywrightForBrowser: true,
    backgroundMode: true,
    privateCaptureMode: false,
    privateCaptureApps: [],
    dryRunMode: false,
  },
  privacy: {
    storeConversationsLocally: true,
    disableCloudProcessing: false,
  },
  shortcuts: {
    toggleChat: "Ctrl+Shift+Space",
    pushToTalk: "Ctrl+Shift+V",
    askScreen: "Ctrl+Shift+S",
    emergencyStop: "Ctrl+Shift+Escape",
    toggleAvatar: "Ctrl+Shift+A",
  },
};

export const App: React.FC = () => {
  const [role] = useState<"avatar" | "chat" | "settings">(() => getWindowRole());
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);

  useEffect(() => {
    document.documentElement.setAttribute("data-window", role);
  }, [role]);

  useEffect(() => {
    if (settings.theme === "system") {
      document.documentElement.removeAttribute("data-theme");
    } else {
      document.documentElement.setAttribute("data-theme", settings.theme);
    }
  }, [settings.theme]);

  useEffect(() => {
    if (isTauriRuntime()) {
      skydeskApi.getSettings().then(setSettings).catch(() => {});
    }
    let unlisten = () => {};
    subscribeEvent<AppSettings>("skydesk://settings-updated", (updated) => {
      setSettings(updated);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten();
  }, []);

  if (role === "avatar") {
    return <AvatarWindow settings={settings} onSettingsSaved={setSettings} />;
  }
  if (role === "settings") {
    return <SettingsWindow settings={settings} onSettingsSaved={setSettings} />;
  }
  return <ChatWindow settings={settings} />;
};

export default App;

