import React, { useCallback, useEffect, useRef, useState } from "react";
import { emit } from "@tauri-apps/api/event";
import {
  Camera,
  Check,
  Copy,
  History,
  Laptop,
  Mic,
  MicOff,
  Plus,
  Send,
  Settings,
  ShieldAlert,
  Square,
  Trash2,
  Volume2,
  VolumeX,
  Zap,
} from "lucide-react";
import type {
  AppSettings,
  AvatarExpression,
  ChatMessage,
  ComputerUseStepEvent,
  Conversation,
  PendingConfirmationEvent,
  QuickAction,
} from "../types/skydesk";
import {
  isTauriRuntime,
  skydeskApi,
  subscribeEvent,
} from "../services/tauriBridge";
import { voiceEngine } from "../services/voiceService";

interface ChatWindowProps {
  settings: AppSettings;
}

function formatTime(iso: string): string {
  try {
    return new Date(iso).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return "";
  }
}

function tierLabel(tier: string | null): string | null {
  if (!tier) return null;
  switch (tier) {
    case "level1_local":
      return "Level 1 · Local";
    case "level2_local_llm":
      return "Level 2 · Local LLM";
    case "level3_cloud":
      return "Level 3 · Cloud";
    case "cached":
      return "Cached";
    default:
      return tier;
  }
}

function inferExpression(text: string, mode: string): AvatarExpression {
  const lower = text.toLowerCase();
  if (mode === "automation") return "focused";
  if (lower.includes("sorry") || lower.includes("unfortunately") || lower.includes("sad")) {
    return "sad";
  }
  if (lower.includes("error") || lower.includes("failed") || lower.includes("cannot")) {
    return "concerned";
  }
  if (lower.includes("awesome") || lower.includes("amazing") || lower.includes("congrats") || (text.includes("!") && lower.includes("great"))) {
    return "excited";
  }
  if (lower.includes("haha") || lower.includes("enjoy") || lower.includes("you're welcome")) {
    return "wink";
  }
  if (
    lower.includes("hello") ||
    lower.includes("hi ") ||
    lower.includes("welcome") ||
    lower.includes("done") ||
    lower.includes("completed") ||
    lower.includes("glad") ||
    lower.includes("happy") ||
    lower.includes("great") ||
    lower.includes("!")
  ) {
    return text.includes("!") && lower.includes("wow") ? "surprised" : "happy";
  }
  if (text.trim().endsWith("?")) return "curious";
  if (mode === "screen") return "curious";
  return "neutral";
}

export function parseConfirmationReply(raw: string): boolean | null {
  const cleaned = raw
    .trim()
    .replace(/[.!?,;:]+$/, "")
    .trim()
    .toLowerCase();
  if (!cleaned) return null;
  const approve = new Set([
    "yes",
    "y",
    "yeah",
    "yep",
    "yup",
    "ok",
    "okay",
    "sure",
    "confirm",
    "confirmed",
    "approve",
    "approved",
    "proceed",
    "go ahead",
    "do it",
    "yes please",
    "yes do it",
    "yes confirm",
    "rename it",
    "delete it",
    "confirm rename",
    "confirm delete",
  ]);
  if (approve.has(cleaned)) return true;

  const decline = new Set([
    "no",
    "n",
    "nope",
    "nah",
    "cancel",
    "stop",
    "deny",
    "denied",
    "decline",
    "declined",
    "reject",
    "abort",
    "don't",
    "dont",
    "do not",
    "no thanks",
    "no cancel",
    "never mind",
    "nevermind",
  ]);
  if (decline.has(cleaned)) return false;

  return null;
}

export const ChatWindow: React.FC<ChatWindowProps> = ({ settings }) => {
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [activeConvId, setActiveConvId] = useState<string>("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [quickActions, setQuickActions] = useState<QuickAction[]>([]);
  const [panelTab, setPanelTab] = useState<"chat" | "history" | "quick_actions">(
    "chat"
  );

  const [input, setInput] = useState("");
  const [includeScreen, setIncludeScreen] = useState(false);
  const [screenPreview, setScreenPreview] = useState<string | null>(null);
  const [computerControlMode, setComputerControlMode] = useState(false);

  const [isGenerating, setIsGenerating] = useState(false);
  const [streamingText, setStreamingText] = useState("");
  const [computerSteps, setComputerSteps] = useState<ComputerUseStepEvent[]>(
    []
  );
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const [isListening, setIsListening] = useState(false);
  const [isSpeaking, setIsSpeaking] = useState(false);
  const [speakResponses, setSpeakResponses] = useState(true);
  const [pendingConfirm, setPendingConfirm] = useState<PendingConfirmationEvent | null>(null);

  // Custom Quick Action creator state
  const [newQaName, setNewQaName] = useState("");
  const [newQaPrompt, setNewQaPrompt] = useState("");

  const clearDialogRef = useRef<HTMLDialogElement | null>(null);
  const messagesEndRef = useRef<HTMLDivElement | null>(null);
  const shouldStreamSpeakRef = useRef(false);
  const activeConvIdRef = useRef(activeConvId);
  activeConvIdRef.current = activeConvId;
  const pendingConfirmRef = useRef<PendingConfirmationEvent | null>(null);
  pendingConfirmRef.current = pendingConfirm;
  const isListeningRef = useRef(isListening);
  isListeningRef.current = isListening;
  const speakResponsesRef = useRef(speakResponses);
  speakResponsesRef.current = speakResponses;
  const voiceSettingsRef = useRef(settings.voice);
  voiceSettingsRef.current = settings.voice;
  const lastPromptModeRef = useRef<"chat" | "voice" | "screen" | "automation">("chat");
  const lastEscTimeRef = useRef(0);
  const captureToggleRef = useRef<() => void>(() => {});
  const newConvRef = useRef<() => void>(() => {});
  const toggleVoiceRef = useRef<() => void>(() => {});

  const loadConversationsAndMessages = useCallback(async (selectId?: string) => {
    if (!isTauriRuntime()) return;
    const convs = await skydeskApi.listConversations();
    setConversations(convs);
    const targetId = selectId || convs[0]?.id || "";
    setActiveConvId(targetId);
    if (targetId) {
      const msgs = await skydeskApi.getMessages(targetId);
      setMessages(msgs);
    } else {
      setMessages([]);
    }
  }, []);

  const loadQuickActions = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const list = await skydeskApi.listQuickActions();
    setQuickActions(list);
  }, []);

  useEffect(() => {
    loadConversationsAndMessages();
    loadQuickActions();
  }, [loadConversationsAndMessages, loadQuickActions]);

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, streamingText, computerSteps]);

  const handleNewConversation = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const created = await skydeskApi.createConversation();
    await loadConversationsAndMessages(created.id);
    setPanelTab("chat");
  }, [loadConversationsAndMessages]);

  const handleCaptureScreenToggle = useCallback(async () => {
    if (includeScreen) {
      setIncludeScreen(false);
      setScreenPreview(null);
      return;
    }
    try {
      setErrorBanner(null);
      const ctx = await skydeskApi.captureScreenContext();
      setScreenPreview(`data:image/jpeg;base64,${ctx.imageBase64Jpeg}`);
      setIncludeScreen(true);
    } catch (err) {
      setErrorBanner(String(err));
    }
  }, [includeScreen]);

  const sendUserPrompt = useCallback(
    async (
      rawText: string,
      opts?: {
        mode?: "chat" | "voice" | "screen" | "automation";
        forceScreen?: boolean;
        forceControl?: boolean;
        speakReply?: boolean;
      }
    ) => {
      const prompt = rawText.trim();
      if (!prompt) return;

      // Allow answering a pending Delete/Rename/Sensitive confirmation via Chat or Voice even while task is paused waiting!
      const activeConfirm = pendingConfirmRef.current;
      if (activeConfirm) {
        setInput("");
        const convId = activeConvIdRef.current || activeConvId;
        const replyMode = opts?.mode ?? "chat";
        setMessages((prev) => [
          ...prev,
          {
            id: `confirm-user-${Date.now()}`,
            conversationId: convId,
            role: "user",
            content: prompt,
            timestamp: new Date().toISOString(),
            sourceMode: replyMode,
            executionTier: null,
            tokensUsed: 0,
            hasScreenshot: false,
          },
        ]);

        const decision = parseConfirmationReply(prompt);
        if (decision !== null) {
          setPendingConfirm(null);
          await skydeskApi.resolveConfirmation(activeConfirm.taskId, decision);
          return;
        }

        const retryMsg =
          "Pending confirmation: reply 'Yes' to approve or 'No' to cancel (or click Approve / Cancel).";
        setMessages((prev) => [
          ...prev,
          {
            id: `confirm-retry-${Date.now()}`,
            conversationId: convId,
            role: "assistant",
            content: retryMsg,
            timestamp: new Date().toISOString(),
            sourceMode: replyMode,
            executionTier: "level1_local",
            tokensUsed: 0,
            hasScreenshot: false,
          },
        ]);
        if (opts?.speakReply || speakResponses || replyMode === "voice") {
          voiceEngine.speak(retryMsg, settings.voice, {
            onStart: () => {
              setIsSpeaking(true);
              skydeskApi.setAvatarState("speaking");
            },
            onAmplitude: (amp, spread = 0.5) => {
              if (isTauriRuntime()) emit("skydesk://voice-amplitude", { amp, spread });
            },
            onEnd: () => {
              setIsSpeaking(false);
              if (isTauriRuntime()) {
                emit("skydesk://voice-amplitude", { amp: 0, spread: 0.5 });
                skydeskApi.setAvatarState("idle");
              }
              if (replyMode === "voice" && pendingConfirmRef.current && !isListeningRef.current) {
                toggleVoiceRef.current();
              }
            },
          });
        }
        return;
      }

      if (isGenerating) return;

      let convId = activeConvId;
      if (!convId && isTauriRuntime()) {
        const c = await skydeskApi.createConversation();
        convId = c.id;
        setActiveConvId(convId);
      }

      const useScreen = opts?.forceScreen ?? includeScreen;
      const useControl = opts?.forceControl ?? computerControlMode;
      const mode =
        opts?.mode ?? (useControl ? "automation" : useScreen ? "screen" : "chat");
      lastPromptModeRef.current = mode;

      setErrorBanner(null);
      setIsGenerating(true);
      setStreamingText("");
      setComputerSteps([]);
      setInput("");
      if (isTauriRuntime()) {
        emit("skydesk://avatar-expression", useControl ? "focused" : "curious");
      }

      const optimisticUser: ChatMessage = {
        id: `temp-${Date.now()}`,
        conversationId: convId,
        role: "user",
        content: prompt,
        timestamp: new Date().toISOString(),
        sourceMode: mode,
        executionTier: null,
        tokensUsed: 0,
        hasScreenshot: useScreen,
      };
      setMessages((prev) => [...prev, optimisticUser]);

      const speechCallbacks = {
        onStart: () => {
          setIsSpeaking(true);
          skydeskApi.setAvatarState("speaking");
        },
        onAmplitude: (amp: number, spread = 0.5) => {
          if (isTauriRuntime()) {
            emit("skydesk://voice-amplitude", { amp, spread });
          }
        },
        onEnd: () => {
          setIsSpeaking(false);
          if (isTauriRuntime()) {
            emit("skydesk://voice-amplitude", { amp: 0, spread: 0.5 });
            skydeskApi.setAvatarState("idle");
          }
        },
      };

      const shouldSpeak = Boolean(opts?.speakReply || speakResponses || mode === "voice");
      shouldStreamSpeakRef.current = false;

      try {
        const payload = await skydeskApi.sendMessage({
          conversationId: convId,
          prompt,
          sourceMode: mode,
          includeScreen: useScreen,
          computerControlMode: useControl,
        });

        const spokenText = payload.spokenSummary || payload.assistantMessage.content;
        if (shouldSpeak) {
          voiceEngine.speak(spokenText, settings.voice, speechCallbacks);
        }

        const expr = inferExpression(payload.assistantMessage.content, mode);
        if (isTauriRuntime()) {
          emit("skydesk://avatar-expression", expr);
        }

        setIncludeScreen(false);
        setScreenPreview(null);
        await loadConversationsAndMessages(convId);
      } catch (err) {
        shouldStreamSpeakRef.current = false;
        if (shouldSpeak) {
          voiceEngine.interruptSpeech();
        }
        setErrorBanner(String(err));
        if (isTauriRuntime()) {
          emit("skydesk://avatar-expression", "concerned");
        }
      } finally {
        setIsGenerating(false);
        setStreamingText("");
      }
    },
    [
      activeConvId,
      computerControlMode,
      includeScreen,
      isGenerating,
      loadConversationsAndMessages,
      settings.voice,
      speakResponses,
    ]
  );

  const toggleVoiceListening = useCallback(async () => {
    if (isListening) {
      voiceEngine.stopListening(
        (active) => {
          setIsListening(active);
          if (isTauriRuntime()) skydeskApi.setMicActive(active);
        },
        (amp) => {
          if (isTauriRuntime()) emit("skydesk://voice-amplitude", amp);
        }
      );
      return;
    }

    setErrorBanner(null);
    setSpeakResponses(true);
    await voiceEngine.startListening(settings.voice, {
      onInterim: (txt) => setInput(txt),
      onFinal: (finalTxt) => {
        setInput("");
        sendUserPrompt(finalTxt, { mode: "voice", speakReply: true });
      },
      onAmplitude: (amp) => {
        if (isTauriRuntime()) emit("skydesk://voice-amplitude", amp);
      },
      onError: (msg) => setErrorBanner(msg),
      onStateChange: (active) => {
        setIsListening(active);
        if (isTauriRuntime()) skydeskApi.setMicActive(active);
      },
    });
  }, [isListening, sendUserPrompt, settings.voice]);

  useEffect(() => {
    captureToggleRef.current = handleCaptureScreenToggle;
    newConvRef.current = handleNewConversation;
    toggleVoiceRef.current = toggleVoiceListening;
  }, [handleCaptureScreenToggle, handleNewConversation, toggleVoiceListening]);

  useEffect(() => {
    let cancelled = false;
    let unStream = () => {};
    let unNav = () => {};
    let unStep = () => {};
    let unVoice = () => {};
    let unConfirmReq = () => {};
    let unConfirmClear = () => {};

    if (isTauriRuntime()) {
      skydeskApi.getPendingConfirmation().then((p) => {
        if (!cancelled && p) setPendingConfirm(p);
      }).catch(() => {});
    }

    subscribeEvent<{ conversationId: string; delta: string }>(
      "skydesk://chat-stream",
      (chunk) => {
        if (chunk.conversationId === activeConvIdRef.current) {
          setStreamingText((prev) => prev + chunk.delta);
        }
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unStream = fn;
    });

    subscribeEvent<{ target: string; tab?: string; mode?: string }>(
      "skydesk://navigation",
      (nav) => {
        if (nav.target !== "chat") return;
        if (nav.tab === "history") setPanelTab("history");
        else if (nav.tab === "quick_actions") setPanelTab("quick_actions");
        else setPanelTab("chat");

        if (nav.mode === "ask_screen") {
          captureToggleRef.current();
        } else if (nav.mode === "computer_control") {
          setComputerControlMode(true);
        } else if (nav.mode === "new_chat") {
          newConvRef.current();
        }
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unNav = fn;
    });

    subscribeEvent<ComputerUseStepEvent>(
      "skydesk://computer-use-step",
      (ev) => {
        setComputerSteps((prev) => [...prev, ev]);
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unStep = fn;
    });

    subscribeEvent<void>("skydesk://trigger-voice", () => {
      toggleVoiceRef.current();
    }).then((fn) => {
      if (cancelled) fn();
      else unVoice = fn;
    });

    subscribeEvent<PendingConfirmationEvent>(
      "skydesk://confirmation-requested",
      (ev) => {
        setPendingConfirm(ev);
        const promptMode = lastPromptModeRef.current;
        if (speakResponsesRef.current || promptMode === "voice") {
          const spokenPrompt = `${ev.summary} Say yes to approve, or no to cancel.`;
          voiceEngine.speak(spokenPrompt, voiceSettingsRef.current, {
            onStart: () => {
              setIsSpeaking(true);
              skydeskApi.setAvatarState("speaking");
            },
            onAmplitude: (amp, spread = 0.5) => {
              if (isTauriRuntime()) emit("skydesk://voice-amplitude", { amp, spread });
            },
            onEnd: () => {
              setIsSpeaking(false);
              if (isTauriRuntime()) {
                emit("skydesk://voice-amplitude", { amp: 0, spread: 0.5 });
                skydeskApi.setAvatarState("idle");
              }
              if (
                lastPromptModeRef.current === "voice" &&
                pendingConfirmRef.current &&
                !isListeningRef.current
              ) {
                toggleVoiceRef.current();
              }
            },
          });
        }
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unConfirmReq = fn;
    });

    subscribeEvent<{ taskId: string; approved: boolean }>(
      "skydesk://confirmation-cleared",
      () => {
        setPendingConfirm(null);
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unConfirmClear = fn;
    });

    const onReveal = () => {
      requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        const now = Date.now();
        if (now - lastEscTimeRef.current < 450) {
          lastEscTimeRef.current = 0;
          if (isTauriRuntime()) skydeskApi.triggerEmergencyStop().catch(() => {});
          setPendingConfirm(null);
        } else {
          lastEscTimeRef.current = now;
        }
      }
    };
    window.addEventListener("focus", onReveal);
    window.addEventListener("keydown", onKeyDown);
    document.addEventListener("visibilitychange", onReveal);

    return () => {
      cancelled = true;
      window.removeEventListener("focus", onReveal);
      window.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("visibilitychange", onReveal);
      unStream();
      unNav();
      unStep();
      unVoice();
      unConfirmReq();
      unConfirmClear();
    };
  }, []);

  const handleCopy = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      window.setTimeout(() => setCopiedId(null), 1600);
    } catch {
      // ignore
    }
  };

  const handleClearConfirmed = async () => {
    clearDialogRef.current?.close();
    if (!activeConvId) return;
    await skydeskApi.clearConversation(activeConvId);
    await loadConversationsAndMessages(activeConvId);
  };

  const handleCreateQuickAction = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newQaName.trim() || !newQaPrompt.trim()) return;
    await skydeskApi.saveQuickAction({
      id: "",
      name: newQaName.trim(),
      description: newQaPrompt.trim(),
      commandPrompt: newQaPrompt.trim(),
      actionType: "natural_language",
      icon: "zap",
      pinned: true,
      usageCount: 0,
    });
    setNewQaName("");
    setNewQaPrompt("");
    await loadQuickActions();
  };

  const runQuickAction = async (qa: QuickAction) => {
    await skydeskApi.markQuickActionUsed(qa.id);
    setPanelTab("chat");
    await sendUserPrompt(qa.commandPrompt, {
      mode: qa.actionType === "natural_language" ? "automation" : "chat",
      forceControl: qa.actionType === "natural_language",
    });
  };

  const pendingConfirmation = pendingConfirm
    ? {
        taskId: pendingConfirm.taskId,
        confirmationReason: pendingConfirm.summary,
        summary: pendingConfirm.summary,
        detail: pendingConfirm.detail,
      }
    : [...computerSteps].reverse().find((s) => s.requiresConfirmation);

  return (
    <div className="flex h-full flex-col bg-[var(--bg-window)] text-[var(--text-primary)]">
      {/* Compact Header */}
      <header className="flex items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2.5">
        <div className="flex items-center gap-2">
          <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-[var(--accent)] text-xs font-bold text-[var(--accent-fg)]">
            SD
          </div>
          <div>
            <h1 className="text-sm font-semibold leading-tight">SKYDESK</h1>
            <p className="text-[11px] text-[var(--text-secondary)]">
              {settings.control.dryRunMode
                ? "Dry-Run Simulation Mode"
                : computerControlMode
                  ? settings.control.privateCaptureMode
                    ? "Control Active · Private Mode"
                    : "Computer Control Active"
                  : "Desktop Companion"}
            </p>
          </div>
        </div>

        <nav aria-label="Chat actions" className="flex items-center gap-1">
          <button
            type="button"
            onClick={handleNewConversation}
            title="New conversation"
            aria-label="New conversation"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg hover:bg-[var(--bg-muted)]"
          >
            <Plus className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={() => setPanelTab(panelTab === "history" ? "chat" : "history")}
            title="Conversation history"
            aria-label="Conversation history"
            aria-pressed={panelTab === "history"}
            className={`inline-flex h-8 w-8 items-center justify-center rounded-lg ${
              panelTab === "history" ? "bg-[var(--bg-muted)] text-[var(--accent)]" : "hover:bg-[var(--bg-muted)]"
            }`}
          >
            <History className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={() =>
              setPanelTab(panelTab === "quick_actions" ? "chat" : "quick_actions")
            }
            title="Quick Actions"
            aria-label="Quick Actions"
            aria-pressed={panelTab === "quick_actions"}
            className={`inline-flex h-8 w-8 items-center justify-center rounded-lg ${
              panelTab === "quick_actions"
                ? "bg-[var(--bg-muted)] text-[var(--accent)]"
                : "hover:bg-[var(--bg-muted)]"
            }`}
          >
            <Zap className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={() => skydeskApi.triggerEmergencyStop()}
            title="Emergency Stop Automation"
            aria-label="Emergency Stop"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-rose-600 hover:bg-rose-500/10"
          >
            <ShieldAlert className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={() => skydeskApi.openWindow("settings")}
            title="Settings"
            aria-label="Open settings"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg hover:bg-[var(--bg-muted)]"
          >
            <Settings className="h-4 w-4" />
          </button>
        </nav>
      </header>

      {!isTauriRuntime() && (
        <div
          role="status"
          className="border-b border-amber-500/30 bg-amber-500/10 px-3.5 py-2 text-[11px] text-amber-800 dark:text-amber-300"
        >
          Browser preview detected — native OS commands require the Tauri desktop window. Run{" "}
          <code className="font-mono font-semibold">npm run tauri dev</code> to launch SKYDESK.
        </div>
      )}

      {/* Panel Views */}
      {panelTab === "history" ? (
        <main className="skydesk-scroll flex-1 overflow-y-auto p-3.5">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-sm font-semibold">Conversation History</h2>
            <button
              type="button"
              onClick={handleNewConversation}
              className="rounded-lg bg-[var(--accent)] px-2.5 py-1 text-xs font-medium text-[var(--accent-fg)]"
            >
              + New Chat
            </button>
          </div>
          <ul className="space-y-1.5">
            {conversations.map((c) => (
              <li
                key={c.id}
                className={`flex items-center justify-between rounded-xl border p-2.5 ${
                  c.id === activeConvId
                    ? "border-[var(--accent)] bg-[var(--bg-surface)]"
                    : "border-[var(--border-subtle)] bg-[var(--bg-surface)]"
                }`}
              >
                <button
                  type="button"
                  onClick={() => {
                    loadConversationsAndMessages(c.id);
                    setPanelTab("chat");
                  }}
                  className="min-w-0 flex-1 text-left"
                >
                  <p className="truncate text-xs font-medium">{c.title}</p>
                  <p className="text-[11px] text-[var(--text-secondary)]">
                    {c.messageCount} messages · {formatTime(c.updatedAt)}
                  </p>
                </button>
                <button
                  type="button"
                  aria-label={`Delete conversation ${c.title}`}
                  onClick={async () => {
                    await skydeskApi.deleteConversation(c.id);
                    await loadConversationsAndMessages();
                  }}
                  className="ml-2 inline-flex h-7 w-7 items-center justify-center rounded-lg text-[var(--text-secondary)] hover:bg-rose-500/10 hover:text-rose-600"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </li>
            ))}
          </ul>
        </main>
      ) : panelTab === "quick_actions" ? (
        <main className="skydesk-scroll flex-1 overflow-y-auto p-3.5">
          <h2 className="mb-2.5 text-sm font-semibold">Quick Actions</h2>
          <div className="grid grid-cols-2 gap-2">
            {quickActions.map((qa) => (
              <button
                key={qa.id}
                type="button"
                onClick={() => runQuickAction(qa)}
                className="flex flex-col items-start rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2.5 text-left transition hover:border-[var(--accent)]"
              >
                <span className="text-xs font-semibold">{qa.name}</span>
                <span className="mt-0.5 line-clamp-2 text-[11px] text-[var(--text-secondary)]">
                  {qa.description}
                </span>
              </button>
            ))}
          </div>

          <form
            onSubmit={handleCreateQuickAction}
            className="mt-4 space-y-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3"
          >
            <h3 className="text-xs font-semibold">Create Custom Action</h3>
            <div>
              <label htmlFor="qa-name" className="block text-[11px] text-[var(--text-secondary)]">
                Action Name
              </label>
              <input
                id="qa-name"
                value={newQaName}
                onChange={(e) => setNewQaName(e.target.value)}
                placeholder="e.g., Check React Docs"
                className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5 text-xs"
              />
            </div>
            <div>
              <label htmlFor="qa-prompt" className="block text-[11px] text-[var(--text-secondary)]">
                Natural-Language Instruction
              </label>
              <input
                id="qa-prompt"
                value={newQaPrompt}
                onChange={(e) => setNewQaPrompt(e.target.value)}
                placeholder="e.g., Open Chrome, search for React docs and summarize"
                className="mt-1 w-full rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-window)] px-2.5 py-1.5 text-xs"
              />
            </div>
            <button
              type="submit"
              className="w-full rounded-lg bg-[var(--accent)] py-1.5 text-xs font-medium text-[var(--accent-fg)]"
            >
              Save Quick Action
            </button>
          </form>
        </main>
      ) : (
        <main className="skydesk-scroll flex-1 overflow-y-auto px-3.5 py-3">
          {messages.length === 0 && !streamingText && (
            <div className="my-8 rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-center">
              <p className="text-sm font-semibold">Hi, I’m SKYDESK</p>
              <p className="mt-1 text-xs text-[var(--text-secondary)]">
                Talk with your mic, ask about your screen, or run Windows actions locally without wasting AI tokens.
              </p>
              <div className="mt-3 flex flex-wrap justify-center gap-1.5">
                {["Open Chrome", "Take screenshot", "Explain what is displayed on my screen"].map(
                  (sample) => (
                    <button
                      key={sample}
                      type="button"
                      onClick={() =>
                        sendUserPrompt(sample, {
                          forceScreen: sample.includes("screen"),
                        })
                      }
                      className="rounded-full border border-[var(--border-subtle)] bg-[var(--bg-muted)] px-2.5 py-1 text-[11px] hover:border-[var(--accent)]"
                    >
                      {sample}
                    </button>
                  )
                )}
              </div>
            </div>
          )}

          <div className="space-y-3">
            {messages.map((msg) => {
              const isUser = msg.role === "user";
              const badge = tierLabel(msg.executionTier);
              return (
                <article
                  key={msg.id}
                  className={`flex flex-col ${isUser ? "items-end" : "items-start"}`}
                >
                  <div
                    className={`max-w-[88%] rounded-2xl px-3.5 py-2.5 text-xs leading-relaxed ${
                      isUser
                        ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                        : "border border-[var(--border-subtle)] bg-[var(--bg-surface)] text-[var(--text-primary)]"
                    }`}
                  >
                    <p className="whitespace-pre-wrap break-words">{msg.content}</p>
                  </div>

                  <div className="mt-1 flex items-center gap-2 px-1 text-[10px] text-[var(--text-secondary)]">
                    <span>{formatTime(msg.timestamp)}</span>
                    {msg.sourceMode === "voice" && <span>· Voice</span>}
                    {msg.hasScreenshot && <span>· Screen</span>}
                    {badge && <span>· {badge}</span>}
                    {!isUser && (
                      <button
                        type="button"
                        onClick={() => handleCopy(msg.id, msg.content)}
                        aria-label="Copy response"
                        className="inline-flex items-center gap-0.5 hover:text-[var(--text-primary)]"
                      >
                        {copiedId === msg.id ? (
                          <Check className="h-3 w-3 text-emerald-500" />
                        ) : (
                          <Copy className="h-3 w-3" />
                        )}
                        <span>{copiedId === msg.id ? "Copied" : "Copy"}</span>
                      </button>
                    )}
                  </div>
                </article>
              );
            })}

            {/* Computer-Use Observe -> Understand -> Plan -> Act -> Verify Timeline */}
            {computerSteps.length > 0 && (
              <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs">
                <p className="mb-1.5 font-semibold">Computer Control Execution</p>
                <ul className="space-y-1">
                  {computerSteps.slice(-6).map((st, idx) => (
                    <li key={`${st.taskId}-${idx}`} className="flex items-start gap-2 text-[11px]">
                      <span className="rounded bg-[var(--bg-muted)] px-1.5 py-0.5 font-mono uppercase">
                        {st.phase}
                      </span>
                      <span className="text-[var(--text-secondary)]">{st.summary}</span>
                    </li>
                  ))}
                </ul>

                {pendingConfirmation && (
                  <div className="mt-2.5 rounded-lg border border-amber-500/40 bg-amber-500/10 p-2.5">
                    <p className="font-semibold text-amber-600 dark:text-amber-400">
                      Sensitive Action Confirmation
                    </p>
                    <p className="mt-0.5 text-[11px]">
                      {pendingConfirmation.confirmationReason || pendingConfirmation.summary}
                    </p>
                    {pendingConfirmation.detail && (
                      <p className="mt-1 whitespace-pre-wrap text-[10px] text-[var(--text-secondary)]">
                        {pendingConfirmation.detail}
                      </p>
                    )}
                    <div className="mt-2 flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        onClick={() => {
                          setPendingConfirm(null);
                          skydeskApi.resolveConfirmation(pendingConfirmation.taskId, true);
                        }}
                        className="rounded-lg bg-amber-600 px-2.5 py-1 text-[11px] font-medium text-white"
                      >
                        Approve Step (Yes)
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setPendingConfirm(null);
                          skydeskApi.resolveConfirmation(pendingConfirmation.taskId, false);
                        }}
                        className="rounded-lg border border-[var(--border-subtle)] px-2.5 py-1 text-[11px]"
                      >
                        Cancel (No)
                      </button>
                      <span className="text-[10px] text-[var(--text-secondary)]">
                        or reply “Yes” / “No” by chat or voice
                      </span>
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* Streaming response preview */}
            {isGenerating && (
              <div className="flex flex-col items-start">
                <div className="max-w-[88%] rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2.5 text-xs leading-relaxed">
                  {streamingText ? (
                    <p className="whitespace-pre-wrap break-words">{streamingText}</p>
                  ) : (
                    <span className="text-[var(--text-secondary)]">Thinking…</span>
                  )}
                </div>
              </div>
            )}
          </div>
          <div ref={messagesEndRef} />
        </main>
      )}

      {/* Error banner */}
      {errorBanner && (
        <div
          role="alert"
          className="mx-3.5 mb-2 flex items-center justify-between rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300"
        >
          <span className="line-clamp-2">{errorBanner}</span>
          <button
            type="button"
            onClick={() => setErrorBanner(null)}
            className="ml-2 font-semibold"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Composer */}
      <footer className="border-t border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3">
        {includeScreen && screenPreview && (
          <div className="mb-2 flex items-center justify-between rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-muted)] p-2">
            <div className="flex items-center gap-2">
              <img
                src={screenPreview}
                alt="Captured screen preview"
                className="h-9 w-16 rounded object-cover"
              />
              <span className="text-[11px] font-medium">
                On-demand screenshot attached
              </span>
            </div>
            <button
              type="button"
              onClick={() => {
                setIncludeScreen(false);
                setScreenPreview(null);
              }}
              className="text-[11px] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            >
              Remove
            </button>
          </div>
        )}

        {/* Toolbar row */}
        <div className="mb-2 flex items-center justify-between gap-1 text-[11px]">
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={handleCaptureScreenToggle}
              aria-pressed={includeScreen}
              className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 transition ${
                includeScreen
                  ? "border-[var(--accent)] bg-sky-500/10 text-[var(--accent)]"
                  : "border-[var(--border-subtle)] hover:bg-[var(--bg-muted)]"
              }`}
            >
              <Camera className="h-3.5 w-3.5" />
              <span>Ask Screen</span>
            </button>
            <button
              type="button"
              onClick={() => setComputerControlMode((v) => !v)}
              aria-pressed={computerControlMode}
              className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 transition ${
                computerControlMode
                  ? "border-amber-500 bg-amber-500/10 text-amber-600 dark:text-amber-400"
                  : "border-[var(--border-subtle)] hover:bg-[var(--bg-muted)]"
              }`}
            >
              <Laptop className="h-3.5 w-3.5" />
              <span>Control</span>
            </button>
            <button
              type="button"
              onClick={() => {
                if (isSpeaking) {
                  voiceEngine.interruptSpeech();
                  setIsSpeaking(false);
                } else {
                  setSpeakResponses((v) => !v);
                }
              }}
              aria-pressed={speakResponses}
              title={isSpeaking ? "Interrupt speech" : "Toggle spoken responses"}
              className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 transition ${
                isSpeaking
                  ? "border-emerald-500 bg-emerald-500/10 text-emerald-600"
                  : speakResponses
                    ? "border-[var(--accent)] bg-sky-500/10 text-[var(--accent)]"
                    : "border-[var(--border-subtle)] hover:bg-[var(--bg-muted)]"
              }`}
            >
              {isSpeaking || speakResponses ? (
                <Volume2 className="h-3.5 w-3.5" />
              ) : (
                <VolumeX className="h-3.5 w-3.5" />
              )}
              <span>{isSpeaking ? "Stop Voice" : "Speak"}</span>
            </button>
          </div>

          <button
            type="button"
            onClick={() => clearDialogRef.current?.showModal()}
            className="text-[var(--text-secondary)] hover:text-rose-600"
          >
            Clear
          </button>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            sendUserPrompt(input);
          }}
          className="flex items-end gap-1.5"
        >
          <button
            type="button"
            onClick={toggleVoiceListening}
            aria-label={isListening ? "Stop microphone" : "Start microphone"}
            aria-pressed={isListening}
            className={`inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl border transition ${
              isListening
                ? "border-emerald-500 bg-emerald-500 text-white"
                : "border-[var(--border-subtle)] bg-[var(--bg-window)] hover:bg-[var(--bg-muted)]"
            }`}
          >
            {isListening ? <MicOff className="h-4 w-4" /> : <Mic className="h-4 w-4" />}
          </button>

          <label htmlFor="chat-input" className="sr-only">
            Message SKYDESK
          </label>
          <textarea
            id="chat-input"
            rows={1}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                sendUserPrompt(input);
              }
            }}
            placeholder={
              pendingConfirm
                ? "Reply 'Yes' to approve or 'No' to cancel..."
                : isListening
                  ? "Listening..."
                  : computerControlMode
                    ? "Give a Windows control instruction..."
                    : "Message SKYDESK..."
            }
            className="max-h-28 min-h-[36px] flex-1 resize-none rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-window)] px-3 py-2 text-xs"
          />

          {pendingConfirm ? (
            <>
              <button
                type="submit"
                disabled={!input.trim()}
                aria-label="Send confirmation reply"
                className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-amber-600 text-white disabled:opacity-45"
              >
                <Send className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={() => {
                  setPendingConfirm(null);
                  skydeskApi.stopGeneration().catch(() => {});
                  setIsGenerating(false);
                  setStreamingText("");
                }}
                aria-label="Stop generation"
                className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-600 text-white"
              >
                <Square className="h-3.5 w-3.5" />
              </button>
            </>
          ) : isGenerating ? (
            <button
              type="button"
              onClick={() => {
                skydeskApi.stopGeneration().catch(() => {});
                setIsGenerating(false);
                setStreamingText("");
              }}
              aria-label="Stop generation"
              className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-600 text-white"
            >
              <Square className="h-3.5 w-3.5" />
            </button>
          ) : (
            <button
              type="submit"
              disabled={!input.trim()}
              aria-label="Send message"
              className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-[var(--accent)] text-[var(--accent-fg)] disabled:opacity-45"
            >
              <Send className="h-4 w-4" />
            </button>
          )}
        </form>
      </footer>

      {/* Native accessible modal confirmation for clearing conversation */}
      <dialog ref={clearDialogRef} aria-labelledby="clear-conv-title">
        <h1 id="clear-conv-title" className="text-base font-semibold">
          Clear conversation?
        </h1>
        <p className="mt-1.5 text-xs text-[var(--text-secondary)]">
          This removes all messages from the current thread stored locally in SQLite.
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
            onClick={handleClearConfirmed}
            className="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-medium text-white"
          >
            Clear Conversation
          </button>
        </form>
      </dialog>
    </div>
  );
};

