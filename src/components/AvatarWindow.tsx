import React, { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { PhysicalSize } from "@tauri-apps/api/dpi";
import { Mic, Eye, Pause, MoreHorizontal, ChevronLeft, ChevronRight } from "lucide-react";
import type {
  AppSettings,
  AvatarExpression,
  AvatarInteractionState,
  AvatarSettings,
  PendingConfirmationEvent,
  PrivacyStatus,
  SavedCustomAvatar,
} from "../types/skydesk";
import { isTauriRuntime, skydeskApi, subscribeEvent } from "../services/tauriBridge";
import { voiceEngine } from "../services/voiceService";
import { AvatarSvg } from "./AvatarSvg";

let hasPlayedOpeningIntro = false;

interface AvatarWindowProps {
  settings: AppSettings;
  onSettingsSaved?: (settings: AppSettings) => void;
}

export function findActiveSavedAvatarIndex(
  savedAvatars: readonly SavedCustomAvatar[],
  avatar: Pick<
    AvatarSettings,
    "customAvatarPath" | "customImageTransform" | "faceOverlayTransform"
  >,
  preferredId?: string | null
): number {
  if (savedAvatars.length === 0 || !avatar.customAvatarPath) {
    return -1;
  }
  if (preferredId) {
    const preferredIdx = savedAvatars.findIndex(
      (av) => av.id === preferredId && av.imageDataUrl === avatar.customAvatarPath
    );
    if (preferredIdx !== -1) return preferredIdx;
  }
  const exactMatchIdx = savedAvatars.findIndex(
    (av) =>
      av.imageDataUrl === avatar.customAvatarPath &&
      JSON.stringify(av.customImageTransform) ===
        JSON.stringify(avatar.customImageTransform ?? {}) &&
      JSON.stringify(av.faceOverlayTransform) ===
        JSON.stringify(avatar.faceOverlayTransform ?? {})
  );
  if (exactMatchIdx !== -1) return exactMatchIdx;
  return savedAvatars.findIndex((av) => av.imageDataUrl === avatar.customAvatarPath);
}

export function getNextSavedAvatarIndex(
  savedCount: number,
  currentIndex: number,
  direction: -1 | 1
): number {
  if (savedCount <= 0) return -1;
  if (currentIndex < 0 || currentIndex >= savedCount) {
    return direction > 0 ? 0 : savedCount - 1;
  }
  return (currentIndex + direction + savedCount) % savedCount;
}

const CONTEXT_MENU_ITEMS: Array<{
  id: string;
  label: string;
  dividerAfter?: boolean;
}> = [
  { id: "open_chat", label: "Open Chat" },
  { id: "start_voice", label: "Start Voice Conversation" },
  { id: "ask_screen", label: "Ask About My Screen" },
  { id: "control_computer", label: "Control My Computer" },
  { id: "quick_actions", label: "Quick Actions" },
  { id: "conversation_history", label: "Conversation History", dividerAfter: true },
  { id: "change_avatar", label: "Change Avatar" },
  { id: "voice_settings", label: "Voice and Language Settings" },
  { id: "ai_provider_settings", label: "AI Provider Settings" },
  { id: "automation_permissions", label: "Automation Permissions" },
  { id: "keyboard_shortcuts", label: "Keyboard Shortcuts", dividerAfter: true },
  { id: "toggle_startup", label: "Launch at Windows Startup" },
  { id: "pause_assistant", label: "Pause Assistant" },
  { id: "hide_avatar", label: "Hide Avatar" },
  { id: "exit_app", label: "Exit Application" },
];

export const AvatarWindow: React.FC<AvatarWindowProps> = ({
  settings,
  onSettingsSaved,
}) => {
  const [avatarState, setAvatarState] = useState<AvatarInteractionState>(
    settings.assistantPaused ? "paused" : "idle"
  );
  const [expression, setExpression] = useState<AvatarExpression>("neutral");
  const [gaze, setGaze] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [amplitude, setAmplitude] = useState(0);
  const [lipSpread, setLipSpread] = useState(0.5);
  const [bubble, setBubble] = useState<string | null>(null);
  const [privacy, setPrivacy] = useState<PrivacyStatus>({
    micActive: false,
    screenCaptureActive: false,
    emergencyStopEngaged: false,
    cloudDisabled: settings.privacy.disableCloudProcessing,
    assistantPaused: settings.assistantPaused,
  });
  const [avatarSize, setAvatarSize] = useState(settings.avatar.size || 200);
  const [savedAvatars, setSavedAvatars] = useState<SavedCustomAvatar[]>([]);
  const [selectedSavedId, setSelectedSavedId] = useState<string | null>(null);
  const [pendingConfirm, setPendingConfirm] = useState<PendingConfirmationEvent | null>(null);
  const [fallbackMenuOpen, setFallbackMenuOpen] = useState(false);
  const [menuPos, setMenuPos] = useState({ x: 12, y: 12 });
  const dragStartRef = useRef<{ x: number; y: number } | null>(null);
  const bubbleTimerRef = useRef<number | null>(null);
  const exprTimerRef = useRef<number | null>(null);
  const lastEscTimeRef = useRef(0);
  const menuPopoverRef = useRef<HTMLDivElement | null>(null);
  const latestPendingSettingsRef = useRef<AppSettings | null>(null);
  const persistingSettingsRef = useRef(false);

  useEffect(() => {
    setAvatarSize(settings.avatar.size || 200);
    if (settings.assistantPaused) {
      setAvatarState("paused");
    }
  }, [settings]);

  // Greet the user with a friendly introduction when the avatar first opens
  useEffect(() => {
    if (hasPlayedOpeningIntro || settings.assistantPaused) return;

    const introText =
      "Hi! I'm SKYDESK, your desktop companion. Click me or ask anytime you need help.";
    const timer = window.setTimeout(() => {
      if (hasPlayedOpeningIntro) return;
      hasPlayedOpeningIntro = true;
      setBubble(introText);
      setExpression("happy");
      if (bubbleTimerRef.current) clearTimeout(bubbleTimerRef.current);
      bubbleTimerRef.current = window.setTimeout(() => setBubble(null), 6500);

      voiceEngine.speak(introText, settings.voice, {
        onStart: () => {
          setAvatarState("speaking");
        },
        onAmplitude: (amp, spread = 0.5) => {
          setAmplitude(amp);
          setLipSpread(spread);
        },
        onEnd: () => {
          setAmplitude(0);
          setLipSpread(0.5);
          setAvatarState("idle");
          window.setTimeout(() => setExpression("neutral"), 1400);
        },
      });
    }, 550);

    return () => clearTimeout(timer);
  }, [settings.assistantPaused, settings.voice]);

  useEffect(() => {
    let cancelled = false;
    let unlistenState = () => {};
    let unlistenPrivacy = () => {};
    let unlistenBubble = () => {};
    let unlistenAmp = () => {};
    let unlistenExpr = () => {};
    let unlistenConfirmReq = () => {};
    let unlistenConfirmClear = () => {};
    let unlistenAvatarsUpdated = () => {};

    const loadSavedAvatars = () => {
      if (!isTauriRuntime()) return;
      skydeskApi
        .listCustomAvatarPresets()
        .then((items) => {
          if (!cancelled) {
            setSavedAvatars(items);
          }
        })
        .catch(() => {});
    };

    loadSavedAvatars();

    subscribeEvent<void>("skydesk://avatars-updated", () => {
      loadSavedAvatars();
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenAvatarsUpdated = fn;
    });

    subscribeEvent<AvatarInteractionState>("skydesk://avatar-state", (s) => {
      setAvatarState(s);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenState = fn;
    });

    subscribeEvent<AvatarExpression>("skydesk://avatar-expression", (expr) => {
      setExpression(expr);
      if (exprTimerRef.current) clearTimeout(exprTimerRef.current);
      exprTimerRef.current = window.setTimeout(() => setExpression("neutral"), 5200);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenExpr = fn;
    });

    subscribeEvent<PrivacyStatus>("skydesk://privacy", (p) => {
      setPrivacy(p);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenPrivacy = fn;
    });

    subscribeEvent<{ text: string; state: AvatarInteractionState }>(
      "skydesk://bubble",
      (payload) => {
        setBubble(payload.text);
        if (bubbleTimerRef.current) clearTimeout(bubbleTimerRef.current);
        bubbleTimerRef.current = window.setTimeout(() => setBubble(null), 5500);
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unlistenBubble = fn;
    });

    subscribeEvent<number | { amp: number; spread?: number }>(
      "skydesk://voice-amplitude",
      (payload) => {
        if (typeof payload === "number") {
          setAmplitude(payload);
        } else {
          setAmplitude(payload.amp ?? 0);
          if (typeof payload.spread === "number") {
            setLipSpread(payload.spread);
          }
        }
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unlistenAmp = fn;
    });

    subscribeEvent<PendingConfirmationEvent>(
      "skydesk://confirmation-requested",
      (ev) => {
        setPendingConfirm(ev);
        setBubble(ev.summary);
        setExpression("concerned");
        if (bubbleTimerRef.current) clearTimeout(bubbleTimerRef.current);
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unlistenConfirmReq = fn;
    });

    subscribeEvent<{ taskId: string; approved: boolean }>(
      "skydesk://confirmation-cleared",
      () => {
        setPendingConfirm(null);
      }
    ).then((fn) => {
      if (cancelled) fn();
      else unlistenConfirmClear = fn;
    });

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
    window.addEventListener("keydown", onKeyDown);

    return () => {
      cancelled = true;
      window.removeEventListener("keydown", onKeyDown);
      unlistenState();
      unlistenPrivacy();
      unlistenBubble();
      unlistenAmp();
      unlistenExpr();
      unlistenConfirmReq();
      unlistenConfirmClear();
      unlistenAvatarsUpdated();
    };
  }, []);

  // Follow desktop mouse movement smoothly when idle (with visibility check & adaptive idle backoff for low CPU)
  useEffect(() => {
    if (
      settings.lightweightMode ||
      !settings.avatar.idleAnimation ||
      !settings.showFloatingAvatar ||
      settings.assistantPaused ||
      avatarState !== "idle"
    ) {
      setGaze({ x: 0, y: 0 });
      return;
    }

    const onLocalMove = (e: PointerEvent) => {
      const cx = window.innerWidth / 2;
      const cy = window.innerHeight / 2;
      const nx = Math.max(-1, Math.min(1, (e.clientX - cx) / 140));
      const ny = Math.max(-1, Math.min(1, (e.clientY - cy) / 140));
      setGaze({ x: nx, y: ny });
    };
    window.addEventListener("pointermove", onLocalMove);

    let active = true;
    let timerId: number | null = null;
    let lastCursor: [number, number] | null = null;
    let idleTicks = 0;

    if (isTauriRuntime()) {
      const win = getCurrentWebviewWindow();
      const poll = async () => {
        if (!active) return;
        let nextDelay = 160;
        if (!document.hidden) {
          try {
            const [cursor, pos, size] = await Promise.all([
              skydeskApi.getCursorPosition(),
              win.outerPosition(),
              win.outerSize(),
            ]);
            if (cursor && active) {
              if (
                lastCursor &&
                Math.abs(lastCursor[0] - cursor[0]) < 2 &&
                Math.abs(lastCursor[1] - cursor[1]) < 2
              ) {
                idleTicks += 1;
                if (idleTicks > 8) nextDelay = 480;
              } else {
                idleTicks = 0;
                const centerX = pos.x + size.width / 2;
                const centerY = pos.y + size.height / 2;
                const nx = Math.max(-1, Math.min(1, (cursor[0] - centerX) / 420));
                const ny = Math.max(-1, Math.min(1, (cursor[1] - centerY) / 360));
                setGaze({ x: nx, y: ny });
              }
              lastCursor = cursor;
            }
          } catch {
            nextDelay = 480;
          }
        } else {
          nextDelay = 600;
        }
        if (active) {
          timerId = window.setTimeout(poll, nextDelay);
        }
      };
      timerId = window.setTimeout(poll, 160);
    }

    return () => {
      active = false;
      window.removeEventListener("pointermove", onLocalMove);
      if (timerId !== null) clearTimeout(timerId);
    };
  }, [
    avatarState,
    settings.assistantPaused,
    settings.avatar.idleAnimation,
    settings.lightweightMode,
    settings.showFloatingAvatar,
  ]);

  const persistCurrentGeometry = useCallback(
    async (sizeOverride?: number) => {
      if (!isTauriRuntime()) return;
      try {
        const win = getCurrentWebviewWindow();
        const pos = await win.outerPosition();
        await skydeskApi.saveAvatarGeometry(
          pos.x,
          pos.y,
          sizeOverride ?? avatarSize
        );
      } catch {
        // ignore
      }
    },
    [avatarSize]
  );

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest("[data-no-drag]")) return;
    const startX = e.screenX;
    const startY = e.screenY;
    dragStartRef.current = { x: startX, y: startY };

    if (!isTauriRuntime()) return;
    let dragStarted = false;

    const onMove = async (moveEv: PointerEvent) => {
      if (dragStarted) return;
      const dx = moveEv.screenX - startX;
      const dy = moveEv.screenY - startY;
      if (dx * dx + dy * dy >= 16) {
        dragStarted = true;
        cleanup();
        try {
          await getCurrentWebviewWindow().startDragging();
          await persistCurrentGeometry();
        } catch {
          // ignore
        }
      }
    };

    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", cleanup);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", cleanup);
  };

  const handleAvatarClick = async (e: React.MouseEvent) => {
    if (dragStartRef.current) {
      const dx = Math.abs(e.screenX - dragStartRef.current.x);
      const dy = Math.abs(e.screenY - dragStartRef.current.y);
      dragStartRef.current = null;
      if (dx > 5 || dy > 5) return;
    }
    if (isTauriRuntime()) {
      await skydeskApi.openWindow("chat");
    }
  };

  const handleContextMenu = async (e: React.MouseEvent) => {
    e.preventDefault();
    if (isTauriRuntime()) {
      try {
        await skydeskApi.showNativeContextMenu();
        return;
      } catch {
        // fall through to accessible HTML menu fallback
      }
    }
    setMenuPos({ x: Math.min(e.clientX, 80), y: Math.min(e.clientY, 80) });
    setFallbackMenuOpen(true);
    menuPopoverRef.current?.showPopover?.();
  };

  const handleResizePointerDown = async (e: React.PointerEvent) => {
    e.stopPropagation();
    const startX = e.screenX;
    const startSize = avatarSize;

    const onMove = async (moveEv: PointerEvent) => {
      const delta = moveEv.screenX - startX;
      const nextSize = Math.max(120, Math.min(380, startSize + delta));
      setAvatarSize(nextSize);
      if (isTauriRuntime()) {
        try {
          await getCurrentWebviewWindow().setSize(
            new PhysicalSize(nextSize + 40, nextSize + 96)
          );
        } catch {
          // ignore
        }
      }
    };

    const onUp = async () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      await persistCurrentGeometry();
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const triggerMenuAction = async (id: string) => {
    setFallbackMenuOpen(false);
    try {
      menuPopoverRef.current?.hidePopover?.();
    } catch {
      // ignore
    }
    if (isTauriRuntime()) {
      await skydeskApi.handleMenuAction(id);
    }
  };

  const activeSavedIndex = findActiveSavedAvatarIndex(
    savedAvatars,
    settings.avatar,
    selectedSavedId
  );
  const activeSavedAvatar =
    activeSavedIndex >= 0 ? savedAvatars[activeSavedIndex] : null;

  const flushSettingsPersist = useCallback(async () => {
    if (persistingSettingsRef.current) return;
    persistingSettingsRef.current = true;
    try {
      while (latestPendingSettingsRef.current) {
        const next = latestPendingSettingsRef.current;
        latestPendingSettingsRef.current = null;
        if (isTauriRuntime()) {
          await skydeskApi.saveSettings(next);
        }
      }
    } catch {
      // ignore persistence errors in overlay
    } finally {
      persistingSettingsRef.current = false;
    }
  }, []);

  const handleSwitchSavedAvatar = useCallback(
    (direction: -1 | 1) => {
      const nextIdx = getNextSavedAvatarIndex(
        savedAvatars.length,
        activeSavedIndex,
        direction
      );
      if (nextIdx < 0) return;
      const target = savedAvatars[nextIdx];
      setSelectedSavedId(target.id);

      const nextSettings: AppSettings = {
        ...settings,
        avatar: {
          ...settings.avatar,
          customAvatarPath: target.imageDataUrl,
          customImageTransform: target.customImageTransform,
          faceOverlayTransform: target.faceOverlayTransform,
        },
      };

      onSettingsSaved?.(nextSettings);
      latestPendingSettingsRef.current = nextSettings;
      void flushSettingsPersist();
    },
    [
      savedAvatars,
      activeSavedIndex,
      settings,
      onSettingsSaved,
      flushSettingsPersist,
    ]
  );

  return (
    <main
      className="relative flex h-full w-full flex-col items-center justify-end p-2"
      style={{ background: "transparent" }}
      onContextMenu={handleContextMenu}
    >
      {/* Subtle translucent speech bubble (with quick Approve/Cancel controls when confirmation is pending) */}
      {(pendingConfirm || (settings.avatar.showSpeechBubble && bubble)) && (
        <div
          data-no-drag
          className="mb-1.5 max-w-[230px] rounded-2xl border border-slate-200/70 bg-white/92 px-3 py-1.5 text-left text-xs font-medium text-slate-800 shadow-sm backdrop-blur-md transition dark:border-slate-700/70 dark:bg-slate-900/92 dark:text-slate-100"
        >
          <button
            type="button"
            onClick={() => skydeskApi.openWindow("chat")}
            className="block w-full text-left"
          >
            <span className="line-clamp-3">
              {pendingConfirm ? pendingConfirm.summary : bubble}
            </span>
          </button>
          {pendingConfirm && (
            <div className="mt-1.5 flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => {
                  const tid = pendingConfirm.taskId;
                  setPendingConfirm(null);
                  setBubble(null);
                  skydeskApi.resolveConfirmation(tid, true);
                }}
                className="rounded-md bg-amber-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-amber-500"
              >
                Approve
              </button>
              <button
                type="button"
                onClick={() => {
                  const tid = pendingConfirm.taskId;
                  setPendingConfirm(null);
                  setBubble(null);
                  skydeskApi.resolveConfirmation(tid, false);
                }}
                className="rounded-md border border-slate-300 px-2 py-0.5 text-[10px] font-medium hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
              >
                Cancel
              </button>
            </div>
          )}
        </div>
      )}

      {/* Active Microphone / Screen Capture / Paused pill indicators */}
      <div className="mb-1 flex items-center gap-1.5" aria-live="polite">
        {privacy.micActive && (
          <span className="inline-flex items-center gap-1 rounded-full bg-emerald-600/90 px-2 py-0.5 text-[11px] font-medium text-white shadow">
            <Mic className="h-3 w-3" /> Listening
          </span>
        )}
        {privacy.screenCaptureActive && (
          <span className="inline-flex items-center gap-1 rounded-full bg-sky-600/90 px-2 py-0.5 text-[11px] font-medium text-white shadow">
            <Eye className="h-3 w-3" /> Screen
          </span>
        )}
        {settings.assistantPaused && (
          <span className="inline-flex items-center gap-1 rounded-full bg-slate-700/90 px-2 py-0.5 text-[11px] font-medium text-white shadow">
            <Pause className="h-3 w-3" /> Paused
          </span>
        )}
      </div>

      {/* Draggable Floating Avatar */}
      <div
        role="button"
        tabIndex={0}
        aria-label="SKYDESK Desktop Companion. Click to open chat, drag to move, right-click for menu."
        onPointerDown={handlePointerDown}
        onClick={handleAvatarClick}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            skydeskApi.openWindow("chat");
          }
        }}
        className="group relative cursor-grab active:cursor-grabbing"
      >
        <AvatarSvg
          preset={settings.avatar.preset}
          customImageUrl={settings.avatar.customAvatarPath}
          customImageTransform={settings.avatar.customImageTransform}
          faceOverlayTransform={settings.avatar.faceOverlayTransform}
          state={avatarState}
          expression={expression}
          gaze={gaze}
          amplitude={amplitude}
          lipSpread={lipSpread}
          size={avatarSize}
          idleAnimation={settings.avatar.idleAnimation}
          lightweightMode={settings.lightweightMode}
          animationSpeed={settings.avatar.animationSpeed}
        />

        {/* Subtle corner controls revealed on hover/focus */}
        <button
          type="button"
          data-no-drag
          aria-label="Open avatar context menu"
          onClick={(e) => {
            e.stopPropagation();
            handleContextMenu(e);
          }}
          className="absolute right-1 top-1 flex h-6 w-6 items-center justify-center rounded-full bg-slate-900/65 text-white opacity-0 backdrop-blur-sm transition group-hover:opacity-100 focus-visible:opacity-100"
        >
          <MoreHorizontal className="h-3.5 w-3.5" />
        </button>

        <div
          data-no-drag
          role="slider"
          tabIndex={0}
          aria-label="Resize avatar"
          aria-valuemin={120}
          aria-valuemax={380}
          aria-valuenow={avatarSize}
          onPointerDown={handleResizePointerDown}
          title="Drag to resize avatar"
          className="absolute bottom-1 right-1 h-4 w-4 cursor-nwse-resize rounded-full border border-white/80 bg-sky-500/80 opacity-0 shadow transition group-hover:opacity-100 focus-visible:opacity-100"
        />
      </div>

      {/* Saved Avatar Switch Arrows */}
      {savedAvatars.length > 0 && (
        <div
          data-no-drag
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => e.stopPropagation()}
          className="mt-1 flex max-w-full items-center gap-0.5 rounded-full border border-slate-200/70 bg-white/85 px-1 py-0.5 text-[10px] font-medium text-slate-700 shadow-sm backdrop-blur-md transition hover:bg-white dark:border-slate-700/70 dark:bg-slate-900/85 dark:text-slate-200 dark:hover:bg-slate-900"
        >
          <button
            type="button"
            data-no-drag
            aria-label="Previous saved avatar"
            title="Previous saved avatar"
            onClick={() => handleSwitchSavedAvatar(-1)}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full hover:bg-sky-500/15 active:scale-95"
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </button>
          <span
            title={
              activeSavedAvatar
                ? `${activeSavedAvatar.name} (${activeSavedIndex + 1}/${savedAvatars.length})`
                : `Switch saved avatars (${savedAvatars.length})`
            }
            className="max-w-[110px] truncate px-1 text-center select-none"
          >
            {activeSavedAvatar
              ? savedAvatars.length > 1
                ? `${activeSavedAvatar.name} (${activeSavedIndex + 1}/${savedAvatars.length})`
                : activeSavedAvatar.name
              : `Avatars (${savedAvatars.length})`}
          </span>
          <button
            type="button"
            data-no-drag
            aria-label="Next saved avatar"
            title="Next saved avatar"
            onClick={() => handleSwitchSavedAvatar(1)}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full hover:bg-sky-500/15 active:scale-95"
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* Accessible HTML Context Menu Popover Fallback */}
      <div
        ref={menuPopoverRef}
        popover="auto"
        id="avatar-fallback-menu"
        style={{
          left: menuPos.x,
          top: menuPos.y,
          display: fallbackMenuOpen ? "block" : undefined,
        }}
        className="z-50 max-h-[85vh] w-60 overflow-y-auto p-1.5 text-xs"
      >
        <div role="menu" aria-label="SKYDESK Companion Menu" className="flex flex-col gap-0.5">
          {CONTEXT_MENU_ITEMS.map((item) => {
            const checked =
              (item.id === "toggle_startup" && settings.startWithWindows) ||
              (item.id === "pause_assistant" && settings.assistantPaused);
            return (
              <React.Fragment key={item.id}>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => triggerMenuAction(item.id)}
                  className="flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left hover:bg-sky-500/15"
                >
                  <span>{item.label}</span>
                  {checked && <span aria-hidden="true">✓</span>}
                </button>
                {item.dividerAfter && (
                  <hr className="my-1 border-[var(--border-subtle)]" />
                )}
              </React.Fragment>
            );
          })}
        </div>
      </div>
    </main>
  );
};

