import React, { useCallback, useEffect, useRef, useState } from "react";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  Bot,
  Check,
  Cpu,
  Keyboard,
  Mic,
  Monitor,
  RotateCcw,
  Shield,
  Sliders,
  Trash2,
  Upload,
  Volume2,
  X,
} from "lucide-react";
import {
  DEFAULT_CUSTOM_IMAGE_TRANSFORM,
  DEFAULT_FACE_OVERLAY_TRANSFORM,
  type AiProviderKind,
  type ApiKeyStatus,
  type AppSettings,
  type AvatarExpression,
  type CustomImageTransform,
  type ExecutionPreference,
  type FaceOverlayTransform,
  type PrivacyStatus,
  type SavedCustomAvatar,
  type UsageSummary,
  type VoiceDeviceInfo,
} from "../types/skydesk";
import {
  isTauriRuntime,
  skydeskApi,
  subscribeEvent,
} from "../services/tauriBridge";
import { voiceEngine } from "../services/voiceService";
import { DEFAULT_MODELS, GEMINI_MODEL_PRESETS } from "../config/models";
import { AvatarSvg } from "./AvatarSvg";

interface SettingsWindowProps {
  settings: AppSettings;
  onSettingsSaved: (updated: AppSettings) => void;
}

type SettingsTab =
  | "general"
  | "avatar"
  | "voice"
  | "ai"
  | "control"
  | "shortcuts"
  | "privacy";

const TABS: Array<{ id: SettingsTab; label: string; icon: React.ReactNode }> = [
  { id: "general", label: "General", icon: <Sliders className="h-4 w-4" /> },
  { id: "avatar", label: "Avatar", icon: <Bot className="h-4 w-4" /> },
  { id: "voice", label: "Voice", icon: <Mic className="h-4 w-4" /> },
  { id: "ai", label: "AI Provider", icon: <Cpu className="h-4 w-4" /> },
  { id: "control", label: "Computer Control", icon: <Monitor className="h-4 w-4" /> },
  { id: "shortcuts", label: "Shortcuts", icon: <Keyboard className="h-4 w-4" /> },
  { id: "privacy", label: "Privacy", icon: <Shield className="h-4 w-4" /> },
];

export const SettingsWindow: React.FC<SettingsWindowProps> = ({
  settings,
  onSettingsSaved,
}) => {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [activeTab, setActiveTab] = useState<SettingsTab>("general");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const [apiKeyInput, setApiKeyInput] = useState("");
  const [keyStatus, setKeyStatus] = useState<ApiKeyStatus | null>(null);
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  const [localProbeResult, setLocalProbeResult] = useState<string | null>(null);
  const [localModels, setLocalModels] = useState<string[]>([]);

  const [mics, setMics] = useState<VoiceDeviceInfo[]>([]);
  const [speakers, setSpeakers] = useState<VoiceDeviceInfo[]>([]);
  const [voices, setVoices] = useState<VoiceDeviceInfo[]>([]);
  const [privacy, setPrivacy] = useState<PrivacyStatus>({
    micActive: false,
    screenCaptureActive: false,
    emergencyStopEngaged: false,
    cloudDisabled: settings.privacy.disableCloudProcessing,
    assistantPaused: settings.assistantPaused,
  });

  // Staged custom avatar editor state (allows full transforms BEFORE confirmation)
  const [stagedAvatar, setStagedAvatar] = useState<{
    imageUrl: string;
    imgTransform: CustomImageTransform;
    faceTransform: FaceOverlayTransform;
  } | null>(null);
  const [savedAvatars, setSavedAvatars] = useState<SavedCustomAvatar[]>([]);
  const [avatarSaveName, setAvatarSaveName] = useState("");
  const [dragTargetLayer, setDragTargetLayer] = useState<"face" | "image">("face");
  const [previewSpeaking, setPreviewSpeaking] = useState(false);
  const [previewAmp, setPreviewAmp] = useState(0);
  const [previewExpr, setPreviewExpr] = useState<AvatarExpression>("neutral");
  const previewDragRef = useRef<{
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);

  useEffect(() => {
    if (!previewSpeaking) {
      setPreviewAmp(0);
      return;
    }
    const id = window.setInterval(() => {
      setPreviewAmp(0.18 + Math.random() * 0.72);
    }, 95);
    return () => clearInterval(id);
  }, [previewSpeaking]);

  const wipeDialogRef = useRef<HTMLDialogElement | null>(null);
  const lastEscTimeRef = useRef(0);

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        const now = Date.now();
        if (now - lastEscTimeRef.current < 450) {
          lastEscTimeRef.current = 0;
          if (isTauriRuntime()) skydeskApi.triggerEmergencyStop().catch(() => {});
        } else {
          lastEscTimeRef.current = now;
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (activeTab === "avatar" && isTauriRuntime() && savedAvatars.length === 0) {
      skydeskApi
        .listCustomAvatarPresets()
        .then(setSavedAvatars)
        .catch(() => {});
    }
  }, [activeTab, savedAvatars.length]);

  const refreshDiagnostics = useCallback(async (provider: AiProviderKind) => {
    if (!isTauriRuntime()) return;
    const [ks, u, priv, sysVoices] = await Promise.all([
      skydeskApi.getApiKeyStatus(provider),
      skydeskApi.getUsageSummary(),
      skydeskApi.getPrivacyStatus(),
      skydeskApi.listSystemVoices(),
    ]);
    setKeyStatus(ks);
    setUsage(u);
    setPrivacy(priv);

    const webVoices: VoiceDeviceInfo[] =
      "speechSynthesis" in window
        ? window.speechSynthesis.getVoices().map((v) => ({
            id: v.name,
            name: `${v.name} (${v.lang})`,
            isDefault: v.default,
          }))
        : [];
    const mergedVoices = [
      { id: "default", name: "System Default Voice", isDefault: true },
      ...sysVoices.filter((v) => v.id !== "default"),
      ...webVoices.filter((wv) => !sysVoices.some((sv) => sv.name === wv.id)),
    ];
    setVoices(mergedVoices);

    const devs = await voiceEngine.enumerateDevices();
    setMics(devs.microphones);
    setSpeakers(devs.speakers);
  }, []);

  useEffect(() => {
    refreshDiagnostics(draft.ai.provider);
  }, [draft.ai.provider, refreshDiagnostics]);

  useEffect(() => {
    let unNav = () => {};
    let unPriv = () => {};
    subscribeEvent<{ target: string; tab?: string }>(
      "skydesk://navigation",
      (nav) => {
        if (nav.target === "settings" && nav.tab) {
          const t = nav.tab as SettingsTab;
          if (TABS.some((x) => x.id === t)) {
            setActiveTab(t);
          }
        }
      }
    ).then((fn) => {
      unNav = fn;
    });

    subscribeEvent<PrivacyStatus>("skydesk://privacy", (p) => {
      setPrivacy(p);
    }).then((fn) => {
      unPriv = fn;
    });

    return () => {
      unNav();
      unPriv();
    };
  }, []);

  const persist = async (next: AppSettings, toast = "Settings saved.") => {
    setDraft(next);
    if (isTauriRuntime()) {
      const saved = await skydeskApi.saveSettings(next);
      onSettingsSaved(saved);
    } else {
      onSettingsSaved(next);
    }
    setStatusMsg(toast);
    window.setTimeout(() => setStatusMsg(null), 2200);
  };

  const handleSaveApiKey = async () => {
    const rawKey = apiKeyInput.trim();
    if (!rawKey) return;

    let targetProvider = draft.ai.provider;
    let nextModel = draft.ai.model;

    if ((rawKey.startsWith("AIza") || rawKey.startsWith("AQ.")) && targetProvider !== "gemini") {
      targetProvider = "gemini";
      nextModel = DEFAULT_MODELS.gemini;
    } else if (rawKey.startsWith("sk-ant-") && targetProvider !== "anthropic") {
      targetProvider = "anthropic";
      nextModel = DEFAULT_MODELS.anthropic;
    }

    if (targetProvider !== draft.ai.provider) {
      await persist(
        {
          ...draft,
          ai: { ...draft.ai, provider: targetProvider, model: nextModel },
        },
        `Switched provider to ${targetProvider} (${nextModel}).`
      );
    }

    const res = await skydeskApi.setApiKey(targetProvider, rawKey);
    setKeyStatus(res);
    setApiKeyInput("");
    setStatusMsg(`API key for ${targetProvider} stored securely (${res.storageBackend}).`);
  };

  const handleClearApiKey = async () => {
    const res = await skydeskApi.clearApiKey(draft.ai.provider);
    setKeyStatus(res);
    setStatusMsg("API key removed from secure vault.");
  };

  const handleProbeLocal = async () => {
    setLocalProbeResult("Checking local model server...");
    try {
      const models = await skydeskApi.probeLocalLlm(
        draft.ai.localEndpoint,
        draft.ai.localBackend
      );
      setLocalModels(models);
      setLocalProbeResult(
        models.length
          ? `Connected (${models.length} model${models.length > 1 ? "s" : ""} found)`
          : "Connected, no models listed yet."
      );
    } catch (err) {
      setLocalProbeResult(String(err));
    }
  };

  const handleUploadCustomAvatar = async () => {
    if (!isTauriRuntime()) return;
    const selected = await openFileDialog({
      multiple: false,
      filters: [{ name: "Images", extensions: ["png", "gif", "jpg", "jpeg", "webp"] }],
    });
    if (typeof selected === "string") {
      const dataUrl = await skydeskApi.importCustomAvatar(selected);
      setStagedAvatar({
        imageUrl: dataUrl,
        imgTransform: {
          ...DEFAULT_CUSTOM_IMAGE_TRANSFORM,
          ...draft.avatar.customImageTransform,
        },
        faceTransform: {
          ...DEFAULT_FACE_OVERLAY_TRANSFORM,
          ...draft.avatar.faceOverlayTransform,
        },
      });
      setStatusMsg("Adjust image and eyes/lips below, then click Confirm & Apply Avatar.");
    }
  };

  const handleOpenCurrentAvatarEditor = () => {
    if (!draft.avatar.customAvatarPath) return;
    setStagedAvatar({
      imageUrl: draft.avatar.customAvatarPath,
      imgTransform: {
        ...DEFAULT_CUSTOM_IMAGE_TRANSFORM,
        ...draft.avatar.customImageTransform,
      },
      faceTransform: {
        ...DEFAULT_FACE_OVERLAY_TRANSFORM,
        ...draft.avatar.faceOverlayTransform,
      },
    });
  };

  const handleConfirmStagedAvatar = async () => {
    if (!stagedAvatar) return;
    setPreviewSpeaking(false);
    await persist(
      {
        ...draft,
        avatar: {
          ...draft.avatar,
          customAvatarPath: stagedAvatar.imageUrl,
          customImageTransform: stagedAvatar.imgTransform,
          faceOverlayTransform: stagedAvatar.faceTransform,
        },
      },
      "Custom avatar confirmed and saved."
    );
    setStagedAvatar(null);
  };

  const handleSaveToAvatarLibrary = async () => {
    if (!stagedAvatar || !isTauriRuntime()) return;
    setPreviewSpeaking(false);
    const saved = await skydeskApi.saveCustomAvatarPreset(
      avatarSaveName.trim() || `Avatar ${savedAvatars.length + 1}`,
      stagedAvatar.imageUrl,
      stagedAvatar.imgTransform,
      stagedAvatar.faceTransform
    );
    setSavedAvatars((prev) => [saved, ...prev]);
    setAvatarSaveName("");
    await persist(
      {
        ...draft,
        avatar: {
          ...draft.avatar,
          customAvatarPath: saved.imageDataUrl,
          customImageTransform: saved.customImageTransform,
          faceOverlayTransform: saved.faceOverlayTransform,
        },
      },
      `Saved '${saved.name}' to app avatars folder and applied.`
    );
    setStagedAvatar(null);
  };

  return (
    <div className="flex h-full bg-[var(--bg-window)] text-[var(--text-primary)]">
      {/* Left Navigation Sidebar */}
      <aside className="flex w-52 shrink-0 flex-col border-r border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3">
        <div className="mb-4 px-2">
          <h1 className="text-sm font-bold">SKYDESK Settings</h1>
          <p className="text-[11px] text-[var(--text-secondary)]">
            Windows Desktop Companion
          </p>
        </div>

        <nav aria-label="Settings sections" className="flex flex-1 flex-col gap-1">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setActiveTab(t.id)}
              aria-current={activeTab === t.id ? "page" : undefined}
              className={`flex items-center gap-2.5 rounded-xl px-3 py-2 text-left text-xs font-medium transition ${
                activeTab === t.id
                  ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                  : "text-[var(--text-primary)] hover:bg-[var(--bg-muted)]"
              }`}
            >
              {t.icon}
              <span>{t.label}</span>
            </button>
          ))}
        </nav>

        {statusMsg && (
          <p
            role="status"
            aria-live="polite"
            className="mt-2 rounded-lg bg-emerald-500/15 px-2.5 py-1.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300"
          >
            {statusMsg}
          </p>
        )}
      </aside>

      {/* Main Content Area */}
      <main className="skydesk-scroll flex-1 overflow-y-auto p-6">
        {activeTab === "general" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">General</h2>

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              {(
                [
                  ["startWithWindows", "Start with Windows"],
                  ["launchMinimized", "Launch minimized to tray"],
                  ["showFloatingAvatar", "Show floating avatar"],
                  ["alwaysOnTop", "Keep floating avatar always on top"],
                  ["rememberAvatarPosition", "Remember avatar position across restarts"],
                  ["assistantPaused", "Pause assistant"],
                  ["lightweightMode", "Lightweight mode (disables animations for older PCs)"],
                ] as const
              ).map(([key, label]) => (
                <label key={key} className="flex cursor-pointer items-center justify-between py-1">
                  <span>{label}</span>
                  <input
                    type="checkbox"
                    checked={Boolean(draft[key])}
                    onChange={(e) => persist({ ...draft, [key]: e.target.checked })}
                    className="h-4 w-4"
                  />
                </label>
              ))}

              <div className="grid grid-cols-2 gap-3 pt-2">
                <div>
                  <label htmlFor="gen-lang" className="block text-[11px] text-[var(--text-secondary)]">
                    Language
                  </label>
                  <select
                    id="gen-lang"
                    value={draft.language}
                    onChange={(e) => persist({ ...draft, language: e.target.value })}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  >
                    <option value="en-US">English (US)</option>
                    <option value="en-GB">English (UK)</option>
                    <option value="es-ES">Español</option>
                    <option value="fr-FR">Français</option>
                    <option value="de-DE">Deutsch</option>
                    <option value="ja-JP">日本語</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="gen-theme" className="block text-[11px] text-[var(--text-secondary)]">
                    Theme
                  </label>
                  <select
                    id="gen-theme"
                    value={draft.theme}
                    onChange={(e) =>
                      persist({
                        ...draft,
                        theme: e.target.value as "system" | "light" | "dark",
                      })
                    }
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  >
                    <option value="system">System Default</option>
                    <option value="light">Light</option>
                    <option value="dark">Dark</option>
                  </select>
                </div>
              </div>
            </div>
          </section>
        )}

        {activeTab === "avatar" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">Avatar Customization</h2>

            <div className="flex items-center gap-6 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4">
              <AvatarSvg
                preset={draft.avatar.preset}
                customImageUrl={draft.avatar.customAvatarPath}
                customImageTransform={draft.avatar.customImageTransform}
                faceOverlayTransform={draft.avatar.faceOverlayTransform}
                state="idle"
                amplitude={0.2}
                size={112}
                idleAnimation={draft.avatar.idleAnimation}
                lightweightMode={draft.lightweightMode}
                animationSpeed={draft.avatar.animationSpeed}
              />

              <div className="flex-1 space-y-2 text-xs">
                <p className="font-medium">Choose Companion Style</p>
                <div className="flex flex-wrap gap-1.5">
                  {[
                    ["orbital", "Orbital Bot"],
                    ["skyfox", "Sky Fox"],
                    ["aura", "Minimal Aura"],
                    ["buddy", "Studio Buddy"],
                  ].map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => {
                        setStagedAvatar(null);
                        persist({
                          ...draft,
                          avatar: { ...draft.avatar, preset: id, customAvatarPath: null },
                        });
                      }}
                      className={`rounded-lg border px-2.5 py-1.5 ${
                        draft.avatar.preset === id && !draft.avatar.customAvatarPath
                          ? "border-[var(--accent)] bg-sky-500/15 font-semibold"
                          : "border-[var(--border-subtle)]"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    onClick={handleUploadCustomAvatar}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] px-2.5 py-1.5 hover:bg-[var(--bg-muted)]"
                  >
                    <Upload className="h-3.5 w-3.5" />
                    <span>Upload Custom PNG/GIF</span>
                  </button>
                  {draft.avatar.customAvatarPath && !stagedAvatar && (
                    <button
                      type="button"
                      onClick={handleOpenCurrentAvatarEditor}
                      className="inline-flex items-center gap-1 rounded-lg border border-sky-500/40 bg-sky-500/10 px-2.5 py-1.5 text-sky-700 hover:bg-sky-500/20 dark:text-sky-300"
                    >
                      <Sliders className="h-3.5 w-3.5" />
                      <span>Adjust Image &amp; Face</span>
                    </button>
                  )}
                  {draft.avatar.customAvatarPath && (
                    <button
                      type="button"
                      onClick={() => {
                        setStagedAvatar(null);
                        persist({
                          ...draft,
                          avatar: { ...draft.avatar, customAvatarPath: null },
                        });
                      }}
                      className="text-rose-600 hover:underline"
                    >
                      Remove Custom
                    </button>
                  )}
                </div>
              </div>
            </div>

            {stagedAvatar && (
              <div className="space-y-4 rounded-2xl border-2 border-sky-500/50 bg-[var(--bg-surface)] p-4 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h3 className="text-sm font-semibold">
                      Custom Image &amp; Animated Face Studio (Preview Before Confirm)
                    </h3>
                    <p className="text-[11px] text-[var(--text-secondary)]">
                      Position/zoom the uploaded image and align the grouped eyes &amp; lips on top before confirming.
                    </p>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setPreviewSpeaking((s) => !s)}
                      className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] ${
                        previewSpeaking
                          ? "border-emerald-500 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                          : "border-[var(--border-subtle)]"
                      }`}
                    >
                      <Volume2 className="h-3.5 w-3.5" />
                      <span>{previewSpeaking ? "Stop Speak Test" : "Test Lip-Sync"}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        setPreviewExpr((e) => (e === "happy" ? "neutral" : "happy"))
                      }
                      className="rounded-lg border border-[var(--border-subtle)] px-2 py-1 text-[11px]"
                    >
                      {previewExpr === "happy" ? "Expr: Happy" : "Expr: Neutral"}
                    </button>
                  </div>
                </div>

                <div className="grid gap-4 md:grid-cols-[200px_1fr]">
                  {/* Interactive Drag Preview */}
                  <div className="flex flex-col items-center gap-2">
                    <div
                      onPointerDown={(e) => {
                        e.currentTarget.setPointerCapture(e.pointerId);
                        const origX =
                          dragTargetLayer === "face"
                            ? stagedAvatar.faceTransform.offsetX
                            : stagedAvatar.imgTransform.offsetX;
                        const origY =
                          dragTargetLayer === "face"
                            ? stagedAvatar.faceTransform.offsetY
                            : stagedAvatar.imgTransform.offsetY;
                        previewDragRef.current = {
                          startX: e.clientX,
                          startY: e.clientY,
                          origX,
                          origY,
                        };
                      }}
                      onPointerMove={(e) => {
                        if (!previewDragRef.current) return;
                        const dx = e.clientX - previewDragRef.current.startX;
                        const dy = e.clientY - previewDragRef.current.startY;
                        if (dragTargetLayer === "face") {
                          const nx = Math.max(-55, Math.min(55, previewDragRef.current.origX + dx * 0.78));
                          const ny = Math.max(-55, Math.min(55, previewDragRef.current.origY + dy * 0.78));
                          setStagedAvatar((prev) =>
                            prev
                              ? {
                                  ...prev,
                                  faceTransform: {
                                    ...prev.faceTransform,
                                    offsetX: Math.round(nx * 10) / 10,
                                    offsetY: Math.round(ny * 10) / 10,
                                  },
                                }
                              : null
                          );
                        } else {
                          const nx = Math.max(-60, Math.min(60, previewDragRef.current.origX + dx * 0.55));
                          const ny = Math.max(-60, Math.min(60, previewDragRef.current.origY + dy * 0.55));
                          setStagedAvatar((prev) =>
                            prev
                              ? {
                                  ...prev,
                                  imgTransform: {
                                    ...prev.imgTransform,
                                    offsetX: Math.round(nx * 10) / 10,
                                    offsetY: Math.round(ny * 10) / 10,
                                  },
                                }
                              : null
                          );
                        }
                      }}
                      onPointerUp={() => {
                        previewDragRef.current = null;
                      }}
                      className="flex h-[180px] w-[180px] cursor-move items-center justify-center rounded-xl border border-dashed border-[var(--border-subtle)] bg-[radial-gradient(#94a3b825_1px,transparent_1px)] [background-size:12px_12px]"
                      title="Drag directly here to position the selected layer"
                    >
                      <AvatarSvg
                        preset={draft.avatar.preset}
                        customImageUrl={stagedAvatar.imageUrl}
                        customImageTransform={stagedAvatar.imgTransform}
                        faceOverlayTransform={stagedAvatar.faceTransform}
                        state={previewSpeaking ? "speaking" : "idle"}
                        expression={previewExpr}
                        amplitude={previewAmp}
                        size={168}
                        idleAnimation={draft.avatar.idleAnimation}
                        lightweightMode={draft.lightweightMode}
                        animationSpeed={draft.avatar.animationSpeed}
                      />
                    </div>

                    <div className="flex w-full gap-1">
                      <button
                        type="button"
                        onClick={() => setDragTargetLayer("face")}
                        className={`flex-1 rounded-lg border px-2 py-1 text-[11px] font-medium ${
                          dragTargetLayer === "face"
                            ? "border-[var(--accent)] bg-sky-500/15"
                            : "border-[var(--border-subtle)]"
                        }`}
                      >
                        Drag Eyes &amp; Lips
                      </button>
                      <button
                        type="button"
                        onClick={() => setDragTargetLayer("image")}
                        className={`flex-1 rounded-lg border px-2 py-1 text-[11px] font-medium ${
                          dragTargetLayer === "image"
                            ? "border-[var(--accent)] bg-sky-500/15"
                            : "border-[var(--border-subtle)]"
                        }`}
                      >
                        Drag Image
                      </button>
                    </div>
                  </div>

                  {/* Transform Sliders for Background Image & Face Group */}
                  <div className="space-y-3">
                    {/* Background Image Layer */}
                    <div className="space-y-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-window)] p-3">
                      <div className="flex items-center justify-between">
                        <span className="font-semibold">Background Image Transform</span>
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() =>
                              setStagedAvatar((prev) =>
                                prev
                                  ? {
                                      ...prev,
                                      imgTransform: {
                                        ...prev.imgTransform,
                                        fitMode: "contain",
                                        frameMode: "free",
                                      },
                                    }
                                  : null
                              )
                            }
                            className={`rounded px-2 py-0.5 text-[11px] ${
                              stagedAvatar.imgTransform.frameMode === "free"
                                ? "bg-sky-500/20 font-semibold text-sky-700 dark:text-sky-300"
                                : "border border-[var(--border-subtle)]"
                            }`}
                          >
                            Full Body
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              setStagedAvatar((prev) =>
                                prev
                                  ? {
                                      ...prev,
                                      imgTransform: {
                                        ...prev.imgTransform,
                                        fitMode: "cover",
                                        frameMode: "circle",
                                      },
                                    }
                                  : null
                              )
                            }
                            className={`rounded px-2 py-0.5 text-[11px] ${
                              stagedAvatar.imgTransform.frameMode === "circle"
                                ? "bg-sky-500/20 font-semibold text-sky-700 dark:text-sky-300"
                                : "border border-[var(--border-subtle)]"
                            }`}
                          >
                            Face Circle
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              setStagedAvatar((prev) =>
                                prev
                                  ? {
                                      ...prev,
                                      imgTransform: { ...DEFAULT_CUSTOM_IMAGE_TRANSFORM },
                                    }
                                  : null
                              )
                            }
                            title="Reset image transform"
                            className="rounded p-1 hover:bg-[var(--bg-muted)]"
                          >
                            <RotateCcw className="h-3 w-3" />
                          </button>
                        </div>
                      </div>

                      <div className="grid grid-cols-2 gap-2.5 text-[11px]">
                        <label>
                          Pos X ({stagedAvatar.imgTransform.offsetX.toFixed(0)}%)
                          <input
                            type="range"
                            min={-60}
                            max={60}
                            step={1}
                            value={stagedAvatar.imgTransform.offsetX}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      imgTransform: {
                                        ...p.imgTransform,
                                        offsetX: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Pos Y ({stagedAvatar.imgTransform.offsetY.toFixed(0)}%)
                          <input
                            type="range"
                            min={-60}
                            max={60}
                            step={1}
                            value={stagedAvatar.imgTransform.offsetY}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      imgTransform: {
                                        ...p.imgTransform,
                                        offsetY: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Zoom ({stagedAvatar.imgTransform.scale.toFixed(2)}x)
                          <input
                            type="range"
                            min={0.4}
                            max={3.0}
                            step={0.05}
                            value={stagedAvatar.imgTransform.scale}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      imgTransform: {
                                        ...p.imgTransform,
                                        scale: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Rotate ({stagedAvatar.imgTransform.rotate.toFixed(0)}°)
                          <input
                            type="range"
                            min={-180}
                            max={180}
                            step={1}
                            value={stagedAvatar.imgTransform.rotate}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      imgTransform: {
                                        ...p.imgTransform,
                                        rotate: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                      </div>
                    </div>

                    {/* Face Eyes + Lips Grouped Layer */}
                    <div className="space-y-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-window)] p-3">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-semibold">
                          Eyes &amp; Lips Overlay (Common Group)
                        </span>
                        <div className="flex items-center gap-2 text-[11px]">
                          <label className="flex items-center gap-1">
                            <input
                              type="checkbox"
                              checked={stagedAvatar.faceTransform.visible}
                              onChange={(e) =>
                                setStagedAvatar((p) =>
                                  p
                                    ? {
                                        ...p,
                                        faceTransform: {
                                          ...p.faceTransform,
                                          visible: e.target.checked,
                                        },
                                      }
                                    : null
                                )
                              }
                            />
                            Show
                          </label>
                          <label className="flex items-center gap-1">
                            <input
                              type="checkbox"
                              checked={stagedAvatar.faceTransform.showCheeks}
                              onChange={(e) =>
                                setStagedAvatar((p) =>
                                  p
                                    ? {
                                        ...p,
                                        faceTransform: {
                                          ...p.faceTransform,
                                          showCheeks: e.target.checked,
                                        },
                                      }
                                    : null
                                )
                              }
                            />
                            Cheeks
                          </label>
                          <label className="flex items-center gap-1">
                            Color
                            <input
                              type="color"
                              value={stagedAvatar.faceTransform.featureColor}
                              onChange={(e) =>
                                setStagedAvatar((p) =>
                                  p
                                    ? {
                                        ...p,
                                        faceTransform: {
                                          ...p.faceTransform,
                                          featureColor: e.target.value,
                                        },
                                      }
                                    : null
                                )
                              }
                              className="h-5 w-6 cursor-pointer rounded border border-[var(--border-subtle)] bg-transparent p-0"
                            />
                          </label>
                          <button
                            type="button"
                            onClick={() =>
                              setStagedAvatar((prev) =>
                                prev
                                  ? {
                                      ...prev,
                                      faceTransform: { ...DEFAULT_FACE_OVERLAY_TRANSFORM },
                                    }
                                  : null
                              )
                            }
                            title="Reset face overlay"
                            className="rounded p-1 hover:bg-[var(--bg-muted)]"
                          >
                            <RotateCcw className="h-3 w-3" />
                          </button>
                        </div>
                      </div>

                      <div className="grid grid-cols-2 gap-2.5 text-[11px]">
                        <label>
                          Face X ({stagedAvatar.faceTransform.offsetX.toFixed(1)})
                          <input
                            type="range"
                            min={-55}
                            max={55}
                            step={0.5}
                            value={stagedAvatar.faceTransform.offsetX}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        offsetX: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Face Y ({stagedAvatar.faceTransform.offsetY.toFixed(1)})
                          <input
                            type="range"
                            min={-55}
                            max={55}
                            step={0.5}
                            value={stagedAvatar.faceTransform.offsetY}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        offsetY: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Scale ({stagedAvatar.faceTransform.scale.toFixed(2)}x)
                          <input
                            type="range"
                            min={0.3}
                            max={2.2}
                            step={0.02}
                            value={stagedAvatar.faceTransform.scale}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        scale: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Rotate ({stagedAvatar.faceTransform.rotate.toFixed(0)}°)
                          <input
                            type="range"
                            min={-45}
                            max={45}
                            step={1}
                            value={stagedAvatar.faceTransform.rotate}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        rotate: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Width X ({stagedAvatar.faceTransform.scaleX.toFixed(2)}x)
                          <input
                            type="range"
                            min={0.6}
                            max={1.6}
                            step={0.02}
                            value={stagedAvatar.faceTransform.scaleX}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        scaleX: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                        <label>
                          Height Y ({stagedAvatar.faceTransform.scaleY.toFixed(2)}x)
                          <input
                            type="range"
                            min={0.6}
                            max={1.6}
                            step={0.02}
                            value={stagedAvatar.faceTransform.scaleY}
                            onChange={(e) =>
                              setStagedAvatar((p) =>
                                p
                                  ? {
                                      ...p,
                                      faceTransform: {
                                        ...p.faceTransform,
                                        scaleY: Number(e.target.value),
                                      },
                                    }
                                  : null
                              )
                            }
                            className="w-full"
                          />
                        </label>
                      </div>
                    </div>
                  </div>
                </div>

                {/* Confirmation & Save to Library */}
                <div className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-3">
                  <div className="flex items-center gap-1.5">
                    <input
                      type="text"
                      value={avatarSaveName}
                      onChange={(e) => setAvatarSaveName(e.target.value)}
                      placeholder="Avatar name (optional)"
                      className="w-40 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5 text-xs"
                    />
                    <button
                      type="button"
                      onClick={handleSaveToAvatarLibrary}
                      className="inline-flex items-center gap-1 rounded-xl border border-sky-500/50 bg-sky-500/15 px-3 py-1.5 font-semibold text-sky-700 hover:bg-sky-500/25 dark:text-sky-300"
                    >
                      <Check className="h-3.5 w-3.5" />
                      <span>Save Avatar &amp; Apply</span>
                    </button>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => {
                        setPreviewSpeaking(false);
                        setStagedAvatar(null);
                      }}
                      className="inline-flex items-center gap-1 rounded-xl border border-[var(--border-subtle)] px-3 py-1.5 hover:bg-[var(--bg-muted)]"
                    >
                      <X className="h-3.5 w-3.5" />
                      <span>Cancel</span>
                    </button>
                    <button
                      type="button"
                      onClick={handleConfirmStagedAvatar}
                      className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-1.5 font-semibold text-[var(--accent-fg)] shadow-sm hover:opacity-95"
                    >
                      <Check className="h-3.5 w-3.5" />
                      <span>Apply Only</span>
                    </button>
                  </div>
                </div>
              </div>
            )}

            {savedAvatars.length > 0 && (
              <div className="space-y-2.5 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
                <p className="font-semibold">Saved Avatars</p>
                <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
                  {savedAvatars.map((av) => (
                    <div
                      key={av.id}
                      className="flex items-center justify-between gap-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-window)] p-2"
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setStagedAvatar(null);
                          persist(
                            {
                              ...draft,
                              avatar: {
                                ...draft.avatar,
                                customAvatarPath: av.imageDataUrl,
                                customImageTransform: av.customImageTransform,
                                faceOverlayTransform: av.faceOverlayTransform,
                              },
                            },
                            `Switched to '${av.name}'.`
                          );
                        }}
                        className="flex min-w-0 flex-1 items-center gap-2 text-left"
                      >
                        <AvatarSvg
                          preset={draft.avatar.preset}
                          customImageUrl={av.imageDataUrl}
                          customImageTransform={av.customImageTransform}
                          faceOverlayTransform={av.faceOverlayTransform}
                          state="idle"
                          amplitude={0}
                          size={36}
                          idleAnimation={false}
                          lightweightMode={true}
                          animationSpeed={1}
                        />
                        <span className="truncate font-medium">{av.name}</span>
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await skydeskApi.deleteCustomAvatarPreset(av.id);
                          setSavedAvatars((prev) => prev.filter((x) => x.id !== av.id));
                        }}
                        title="Delete saved avatar"
                        className="rounded p-1 text-rose-600 hover:bg-rose-500/10"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            )}

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              <div>
                <div className="flex justify-between">
                  <label htmlFor="av-size">Avatar Size</label>
                  <span>{draft.avatar.size}px</span>
                </div>
                <input
                  id="av-size"
                  type="range"
                  min={120}
                  max={360}
                  value={draft.avatar.size}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      avatar: { ...draft.avatar, size: Number(e.target.value) },
                    })
                  }
                  className="mt-1 w-full"
                />
              </div>

              <div>
                <div className="flex justify-between">
                  <label htmlFor="av-speed">Animation Speed</label>
                  <span>{draft.avatar.animationSpeed.toFixed(1)}x</span>
                </div>
                <input
                  id="av-speed"
                  type="range"
                  min={0.5}
                  max={2.0}
                  step={0.1}
                  value={draft.avatar.animationSpeed}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      avatar: {
                        ...draft.avatar,
                        animationSpeed: Number(e.target.value),
                      },
                    })
                  }
                  className="mt-1 w-full"
                />
              </div>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Show subtle speech bubble</span>
                <input
                  type="checkbox"
                  checked={draft.avatar.showSpeechBubble}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      avatar: { ...draft.avatar, showSpeechBubble: e.target.checked },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Enable idle breathing & blinking animation</span>
                <input
                  type="checkbox"
                  checked={draft.avatar.idleAnimation}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      avatar: { ...draft.avatar, idleAnimation: e.target.checked },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>
            </div>
          </section>
        )}

        {activeTab === "voice" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">Voice & Language</h2>

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              <div>
                <label htmlFor="v-mic" className="block text-[11px] text-[var(--text-secondary)]">
                  Microphone Device
                </label>
                <select
                  id="v-mic"
                  value={draft.voice.microphoneId}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: { ...draft.voice, microphoneId: e.target.value },
                    })
                  }
                  className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                >
                  {mics.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label htmlFor="v-spk" className="block text-[11px] text-[var(--text-secondary)]">
                  Output Speaker
                </label>
                <select
                  id="v-spk"
                  value={draft.voice.speakerId}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: { ...draft.voice, speakerId: e.target.value },
                    })
                  }
                  className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                >
                  {speakers.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
              </div>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Realistic Human Neural Voice (Gemini TTS, falls back to offline TTS)</span>
                <input
                  type="checkbox"
                  checked={draft.voice.preferNeuralTts ?? true}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: { ...draft.voice, preferNeuralTts: e.target.checked },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              {(draft.voice.preferNeuralTts ?? true) && (
                <div>
                  <span className="block text-[11px] text-[var(--text-secondary)]">
                    Neural Voice Persona
                  </span>
                  <div className="mt-1.5 flex flex-wrap gap-1.5">
                    {["Aoede", "Kore", "Zephyr", "Puck", "Fenrir"].map((persona) => {
                      const active = (draft.voice.neuralVoiceName ?? "Aoede") === persona;
                      return (
                        <button
                          key={persona}
                          type="button"
                          onClick={() =>
                            persist(
                              {
                                ...draft,
                                voice: { ...draft.voice, neuralVoiceName: persona },
                              },
                              `Neural voice set to ${persona}`
                            )
                          }
                          className={`rounded-lg border px-2.5 py-1 text-xs ${
                            active
                              ? "border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-fg)]"
                              : "border-[var(--border-subtle)] hover:bg-[var(--bg-muted)]"
                          }`}
                        >
                          {persona}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              <div>
                <label htmlFor="v-voice" className="block text-[11px] text-[var(--text-secondary)]">
                  Offline Fallback Voice (Windows SAPI / Linux espeak-ng)
                </label>
                <select
                  id="v-voice"
                  value={draft.voice.voiceName}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: { ...draft.voice, voiceName: e.target.value },
                    })
                  }
                  className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                >
                  {voices.map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.name}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <div className="flex justify-between">
                  <label htmlFor="v-rate">Speech Speed</label>
                  <span>{draft.voice.speechRate.toFixed(1)}x</span>
                </div>
                <input
                  id="v-rate"
                  type="range"
                  min={0.6}
                  max={1.8}
                  step={0.1}
                  value={draft.voice.speechRate}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: { ...draft.voice, speechRate: Number(e.target.value) },
                    })
                  }
                  className="mt-1 w-full"
                />
              </div>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Push-to-Talk mode (Recommended for low CPU/battery)</span>
                <input
                  type="checkbox"
                  checked={draft.voice.pushToTalk}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: {
                        ...draft.voice,
                        pushToTalk: e.target.checked,
                        continuousListening: e.target.checked
                          ? false
                          : draft.voice.continuousListening,
                      },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Continuous listening mode</span>
                <input
                  type="checkbox"
                  checked={draft.voice.continuousListening}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      voice: {
                        ...draft.voice,
                        continuousListening: e.target.checked,
                        pushToTalk: e.target.checked ? false : draft.voice.pushToTalk,
                      },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              <button
                type="button"
                onClick={() =>
                  voiceEngine.speak(
                    "Hello! SKYDESK voice synthesis is ready.",
                    draft.voice
                  )
                }
                className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 font-medium hover:bg-[var(--bg-muted)]"
              >
                Test Voice Output
              </button>
            </div>
          </section>
        )}

        {activeTab === "ai" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">AI Architecture & Usage</h2>

            {/* Usage Dashboard Card */}
            {usage && (
              <div className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
                <div className="mb-2 flex items-center gap-2 font-semibold">
                  <Activity className="h-4 w-4 text-[var(--accent)]" />
                  <span>Hybrid Cost & Token Dashboard</span>
                </div>
                <div className="grid grid-cols-4 gap-2 text-center">
                  <div className="rounded-xl bg-[var(--bg-muted)] p-2">
                    <p className="text-base font-bold">{usage.level1LocalRequests}</p>
                    <p className="text-[10px] text-[var(--text-secondary)]">Level 1 Local</p>
                  </div>
                  <div className="rounded-xl bg-[var(--bg-muted)] p-2">
                    <p className="text-base font-bold">{usage.level2LocalLlmRequests}</p>
                    <p className="text-[10px] text-[var(--text-secondary)]">Level 2 LLM</p>
                  </div>
                  <div className="rounded-xl bg-[var(--bg-muted)] p-2">
                    <p className="text-base font-bold">{usage.level3CloudRequests}</p>
                    <p className="text-[10px] text-[var(--text-secondary)]">Level 3 Cloud</p>
                  </div>
                  <div className="rounded-xl bg-[var(--bg-muted)] p-2">
                    <p className="text-base font-bold">{usage.cachedRequests}</p>
                    <p className="text-[10px] text-[var(--text-secondary)]">Cache Hits</p>
                  </div>
                </div>
                <p className="mt-2 text-[11px] text-[var(--text-secondary)]">
                  Estimated tokens today: <strong>{usage.estimatedTokensToday.toLocaleString()}</strong> /{" "}
                  {usage.dailyTokenLimit.toLocaleString()} · Total requests: {usage.totalRequests}
                </p>
              </div>
            )}

            {/* Cloud Provider & Credential Manager */}
            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              <h3 className="font-semibold">Level 3 · Cloud Reasoning Provider</h3>

              <div className="space-y-3">
                <div>
                  <span className="block text-[11px] text-[var(--text-secondary)]">
                    Provider
                  </span>
                  <div
                    role="group"
                    aria-label="Select AI Provider"
                    className="mt-1.5 grid grid-cols-2 gap-1.5 sm:grid-cols-4"
                  >
                    {(
                      [
                        ["openai", "OpenAI", DEFAULT_MODELS.openai],
                        ["anthropic", "Anthropic", DEFAULT_MODELS.anthropic],
                        ["gemini", "Google Gemini", DEFAULT_MODELS.gemini],
                        ["openai_compatible", "Compatible", DEFAULT_MODELS.openai_compatible],
                      ] as const
                    ).map(([id, label, defaultModel]) => {
                      const active = draft.ai.provider === id;
                      return (
                        <button
                          key={id}
                          type="button"
                          aria-pressed={active}
                          onClick={() =>
                            persist(
                              {
                                ...draft,
                                ai: {
                                  ...draft.ai,
                                  provider: id,
                                  model:
                                    draft.ai.provider === id
                                      ? draft.ai.model
                                      : defaultModel,
                                },
                              },
                              `Provider set to ${label}`
                            )
                          }
                          className={`rounded-lg border px-2.5 py-2 text-center text-xs font-medium transition ${
                            active
                              ? "border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-fg)]"
                              : "border-[var(--border-subtle)] bg-[var(--bg-window)] hover:bg-[var(--bg-muted)]"
                          }`}
                        >
                          {label}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div>
                  <label htmlFor="ai-model" className="block text-[11px] text-[var(--text-secondary)]">
                    Model
                  </label>
                  <input
                    id="ai-model"
                    value={draft.ai.model}
                    onChange={(e) =>
                      setDraft({ ...draft, ai: { ...draft.ai, model: e.target.value } })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                  {draft.ai.provider === "gemini" && (
                    <div className="mt-1.5 flex flex-wrap gap-1.5">
                      {GEMINI_MODEL_PRESETS.map((preset) => (
                        <button
                          key={preset.id}
                          type="button"
                          onClick={() =>
                            persist(
                              {
                                ...draft,
                                ai: { ...draft.ai, model: preset.id },
                              },
                              `Model set to ${preset.id}`
                            )
                          }
                          className={`rounded-md border px-2 py-0.5 text-[10px] ${
                            draft.ai.model === preset.id
                              ? "border-[var(--accent)] bg-sky-500/15 font-semibold"
                              : "border-[var(--border-subtle)] hover:bg-[var(--bg-muted)]"
                          }`}
                        >
                          {preset.label}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {draft.ai.provider === "openai_compatible" && (
                <div>
                  <label htmlFor="ai-base" className="block text-[11px] text-[var(--text-secondary)]">
                    Base URL
                  </label>
                  <input
                    id="ai-base"
                    value={draft.ai.baseUrl}
                    onChange={(e) =>
                      setDraft({ ...draft, ai: { ...draft.ai, baseUrl: e.target.value } })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                </div>
              )}

              <div>
                <label htmlFor="ai-key" className="block text-[11px] text-[var(--text-secondary)]">
                  API Key ({keyStatus?.storageBackend ?? "Secure Vault"})
                </label>
                <div className="mt-1 flex gap-2">
                  <input
                    id="ai-key"
                    type="password"
                    value={apiKeyInput}
                    onChange={(e) => setApiKeyInput(e.target.value)}
                    placeholder={
                      keyStatus?.configured
                        ? `Configured (${keyStatus.maskedPreview})`
                        : "Enter provider API key..."
                    }
                    className="flex-1 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                  <button
                    type="button"
                    onClick={handleSaveApiKey}
                    className="rounded-lg bg-[var(--accent)] px-3 py-1.5 font-medium text-[var(--accent-fg)]"
                  >
                    Save Key
                  </button>
                  {keyStatus?.configured && (
                    <button
                      type="button"
                      onClick={handleClearApiKey}
                      className="rounded-lg border border-[var(--border-subtle)] px-2.5 py-1.5 text-rose-600"
                    >
                      Remove
                    </button>
                  )}
                </div>
              </div>

              <div className="grid grid-cols-3 gap-2 pt-1">
                <div>
                  <label htmlFor="ai-pref" className="block text-[11px] text-[var(--text-secondary)]">
                    Routing Strategy
                  </label>
                  <select
                    id="ai-pref"
                    value={draft.ai.executionPreference}
                    onChange={(e) =>
                      persist({
                        ...draft,
                        ai: {
                          ...draft.ai,
                          executionPreference: e.target.value as ExecutionPreference,
                        },
                      })
                    }
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2 py-1.5"
                  >
                    <option value="hybrid_cost_saver">Hybrid Cost-Saver</option>
                    <option value="prefer_local">Prefer Local</option>
                    <option value="cloud_priority">Cloud Priority</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="ai-daily" className="block text-[11px] text-[var(--text-secondary)]">
                    Daily Token Limit
                  </label>
                  <input
                    id="ai-daily"
                    type="number"
                    value={draft.ai.dailyTokenLimit}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        ai: { ...draft.ai, dailyTokenLimit: Number(e.target.value) },
                      })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2 py-1.5"
                  />
                </div>

                <div>
                  <label htmlFor="ai-max" className="block text-[11px] text-[var(--text-secondary)]">
                    Max Response Tokens
                  </label>
                  <input
                    id="ai-max"
                    type="number"
                    value={draft.ai.maxResponseTokens}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        ai: { ...draft.ai, maxResponseTokens: Number(e.target.value) },
                      })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2 py-1.5"
                  />
                </div>
              </div>

              <label className="flex cursor-pointer items-center justify-between pt-1">
                <span>Enable response cache to avoid repeated API charges</span>
                <input
                  type="checkbox"
                  checked={draft.ai.cacheEnabled}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      ai: { ...draft.ai, cacheEnabled: e.target.checked },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>
            </div>

            {/* Level 2 Local LLM Configuration */}
            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              <div className="flex items-center justify-between">
                <h3 className="font-semibold">Level 2 · Lightweight Local Model (CPU)</h3>
                <input
                  type="checkbox"
                  aria-label="Enable local LLM"
                  checked={draft.ai.localEnabled}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      ai: { ...draft.ai, localEnabled: e.target.checked },
                    })
                  }
                  className="h-4 w-4"
                />
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label htmlFor="l2-back" className="block text-[11px] text-[var(--text-secondary)]">
                    Local Runtime
                  </label>
                  <select
                    id="l2-back"
                    value={draft.ai.localBackend}
                    onChange={(e) =>
                      persist({
                        ...draft,
                        ai: { ...draft.ai, localBackend: e.target.value },
                      })
                    }
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  >
                    <option value="ollama">Ollama (CPU quantized)</option>
                    <option value="llama_cpp">llama.cpp server</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="l2-ep" className="block text-[11px] text-[var(--text-secondary)]">
                    Endpoint
                  </label>
                  <input
                    id="l2-ep"
                    value={draft.ai.localEndpoint}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        ai: { ...draft.ai, localEndpoint: e.target.value },
                      })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                </div>

                <div>
                  <label htmlFor="l2-model" className="block text-[11px] text-[var(--text-secondary)]">
                    Local Model Name
                  </label>
                  <input
                    id="l2-model"
                    list="local-model-suggestions"
                    value={draft.ai.localModel}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        ai: { ...draft.ai, localModel: e.target.value },
                      })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                  <datalist id="local-model-suggestions">
                    {localModels.map((m) => (
                      <option key={m} value={m} />
                    ))}
                  </datalist>
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <div>
                    <label htmlFor="l2-thr" className="block text-[11px] text-[var(--text-secondary)]">
                      CPU Threads
                    </label>
                    <input
                      id="l2-thr"
                      type="number"
                      min={1}
                      max={16}
                      value={draft.ai.localCpuThreads}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          ai: { ...draft.ai, localCpuThreads: Number(e.target.value) },
                        })
                      }
                      onBlur={() => persist(draft)}
                      className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2 py-1.5"
                    />
                  </div>
                  <div>
                    <label htmlFor="l2-ram" className="block text-[11px] text-[var(--text-secondary)]">
                      RAM Cap (MB)
                    </label>
                    <input
                      id="l2-ram"
                      type="number"
                      min={512}
                      max={16384}
                      step={256}
                      value={draft.ai.localMemoryLimitMb}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          ai: {
                            ...draft.ai,
                            localMemoryLimitMb: Number(e.target.value),
                          },
                        })
                      }
                      onBlur={() => persist(draft)}
                      className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2 py-1.5"
                    />
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-3">
                <button
                  type="button"
                  onClick={handleProbeLocal}
                  className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 font-medium hover:bg-[var(--bg-muted)]"
                >
                  Test Local Model Connection
                </button>
                {localProbeResult && (
                  <span className="text-[11px] text-[var(--text-secondary)]">
                    {localProbeResult}
                  </span>
                )}
              </div>
            </div>
          </section>
        )}

        {activeTab === "control" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">Computer Control & Safety</h2>

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              {(
                [
                  ["allowMouse", "Allow mouse movement, clicking, dragging & scrolling"],
                  ["allowKeyboard", "Allow keyboard typing and shortcuts"],
                  ["allowScreenshot", "Allow on-demand screen capture"],
                  ["confirmSensitiveActions", "Require confirmation before sensitive operations (delete & rename always ask)"],
                  ["usePlaywrightForBrowser", "Use Playwright bridge for multi-step browser tasks when installed"],
                  ["backgroundMode", "Background mode (prefer UI Automation / Playwright without hijacking cursor)"],
                  ["privateCaptureMode", "Private capture mode (crop screenshots strictly to active/allowed window)"],
                  ["dryRunMode", "Dry-run simulation mode (preview planned actions without modifying OS or files)"],
                ] as const
              ).map(([key, label]) => (
                <label key={key} className="flex cursor-pointer items-center justify-between py-1">
                  <span>{label}</span>
                  <input
                    type="checkbox"
                    checked={Boolean(
                      draft.control[key] ?? (key === "backgroundMode" ? true : false)
                    )}
                    onChange={(e) =>
                      persist({
                        ...draft,
                        control: { ...draft.control, [key]: e.target.checked },
                      })
                    }
                    className="h-4 w-4"
                  />
                </label>
              ))}

              {draft.control.privateCaptureMode && (
                <div>
                  <label htmlFor="ctrl-private-apps" className="block text-[11px] text-[var(--text-secondary)]">
                    Private Capture Allowed Apps (optional, comma-separated window/app names)
                  </label>
                  <input
                    id="ctrl-private-apps"
                    placeholder="Leave blank to capture only active non-SKYDESK window"
                    value={(draft.control.privateCaptureApps || []).join(", ")}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        control: {
                          ...draft.control,
                          privateCaptureApps: e.target.value
                            .split(",")
                            .map((s) => s.trim())
                            .filter(Boolean),
                        },
                      })
                    }
                    onBlur={() => persist(draft)}
                    className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                  />
                </div>
              )}

              <div>
                <label htmlFor="ctrl-allowed" className="block text-[11px] text-[var(--text-secondary)]">
                  Allowed Applications (comma-separated)
                </label>
                <input
                  id="ctrl-allowed"
                  value={draft.control.allowedApps.join(", ")}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      control: {
                        ...draft.control,
                        allowedApps: e.target.value
                          .split(",")
                          .map((s) => s.trim())
                          .filter(Boolean),
                      },
                    })
                  }
                  onBlur={() => persist(draft)}
                  className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                />
              </div>

              <div>
                <label htmlFor="ctrl-blocked" className="block text-[11px] text-[var(--text-secondary)]">
                  Blocked Applications (comma-separated)
                </label>
                <input
                  id="ctrl-blocked"
                  value={draft.control.blockedApps.join(", ")}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      control: {
                        ...draft.control,
                        blockedApps: e.target.value
                          .split(",")
                          .map((s) => s.trim())
                          .filter(Boolean),
                      },
                    })
                  }
                  onBlur={() => persist(draft)}
                  className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5"
                />
              </div>

              <p className="text-[11px] text-[var(--text-secondary)]">
                Emergency kill switch: press <strong>Esc twice</strong> inside any SKYDESK window or{" "}
                <strong>{draft.shortcuts.emergencyStop}</strong> globally to stop automation and release held modifier keys.
              </p>

              <div className="flex items-center gap-2 pt-1">
                <button
                  type="button"
                  onClick={() => skydeskApi.triggerEmergencyStop()}
                  className="rounded-lg bg-rose-600 px-3 py-1.5 font-medium text-white"
                >
                  Trigger Emergency Stop
                </button>
                <button
                  type="button"
                  onClick={() => skydeskApi.resetEmergencyStop()}
                  className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5"
                >
                  Reset Emergency Stop
                </button>
              </div>
            </div>
          </section>
        )}

        {activeTab === "shortcuts" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">Keyboard Shortcuts</h2>

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              {(
                [
                  ["toggleChat", "Toggle Chat Window"],
                  ["pushToTalk", "Voice Activation / Push-to-Talk"],
                  ["askScreen", "Ask About Current Screen"],
                  ["emergencyStop", "Emergency Stop Automation"],
                  ["toggleAvatar", "Show / Hide Floating Avatar"],
                ] as const
              ).map(([key, label]) => (
                <div key={key} className="flex items-center justify-between gap-4">
                  <label htmlFor={`sc-${key}`}>{label}</label>
                  <input
                    id={`sc-${key}`}
                    value={draft.shortcuts[key]}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        shortcuts: { ...draft.shortcuts, [key]: e.target.value },
                      })
                    }
                    onBlur={() => persist(draft, "Global shortcuts updated.")}
                    className="w-48 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5 font-mono text-[11px]"
                  />
                </div>
              ))}
            </div>
          </section>
        )}

        {activeTab === "privacy" && (
          <section className="max-w-xl space-y-4">
            <h2 className="text-base font-semibold">Privacy & Live Sensors</h2>

            <div className="grid grid-cols-2 gap-3 text-xs">
              <div className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3.5">
                <p className="text-[11px] text-[var(--text-secondary)]">Microphone Status</p>
                <p className="mt-1 font-semibold">
                  {privacy.micActive ? "Active (Listening)" : "Off (No background recording)"}
                </p>
              </div>
              <div className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3.5">
                <p className="text-[11px] text-[var(--text-secondary)]">Screen Capture Status</p>
                <p className="mt-1 font-semibold">
                  {privacy.screenCaptureActive
                    ? "Capturing on-demand"
                    : "Idle (On-demand only)"}
                </p>
              </div>
            </div>

            <div className="space-y-3 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs">
              <label className="flex cursor-pointer items-center justify-between">
                <span>Store conversation history locally in SQLite</span>
                <input
                  type="checkbox"
                  checked={draft.privacy.storeConversationsLocally}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      privacy: {
                        ...draft.privacy,
                        storeConversationsLocally: e.target.checked,
                      },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between">
                <span>Disable all cloud AI processing (Local / offline only)</span>
                <input
                  type="checkbox"
                  checked={draft.privacy.disableCloudProcessing}
                  onChange={(e) =>
                    persist({
                      ...draft,
                      privacy: {
                        ...draft.privacy,
                        disableCloudProcessing: e.target.checked,
                      },
                    })
                  }
                  className="h-4 w-4"
                />
              </label>

              <div className="flex flex-wrap gap-2 pt-2">
                <button
                  type="button"
                  onClick={async () => {
                    await skydeskApi.clearResponseCache();
                    setStatusMsg("Cached AI responses cleared.");
                  }}
                  className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 hover:bg-[var(--bg-muted)]"
                >
                  Clear Cached Data
                </button>
                <button
                  type="button"
                  onClick={() => wipeDialogRef.current?.showModal()}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3 py-1.5 font-medium text-white"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>Clear All Conversation History</span>
                </button>
              </div>
            </div>
          </section>
        )}
      </main>

      <dialog ref={wipeDialogRef} aria-labelledby="wipe-history-title">
        <h1 id="wipe-history-title" className="text-base font-semibold">
          Delete all conversation history?
        </h1>
        <p className="mt-1.5 text-xs text-[var(--text-secondary)]">
          This permanently removes all local conversations and messages from SKYDESK.
        </p>
        <form method="dialog" className="mt-4 flex justify-end gap-2">
          <button
            value="cancel"
            autoFocus
            className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 text-xs font-medium"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={async () => {
              wipeDialogRef.current?.close();
              await skydeskApi.clearAllHistory();
              setStatusMsg("All conversation history deleted.");
            }}
            className="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-medium text-white"
          >
            Delete Everything
          </button>
        </form>
      </dialog>
    </div>
  );
};

