pub mod ai;
pub mod computer_use;
pub mod models;
pub mod security;
pub mod storage;
pub mod windows_native;

use ai::level1::LocalUiSignal;
use ai::router::route_chat_request;
use base64::Engine;
use chrono::Utc;
use computer_use::agent::{
    run_computer_use_task, ConfirmationHub, OperatorContext, PendingConfirmationInfo,
};
use models::{
    AiProviderKind, ApiKeyStatus, AppSettings, AvatarInteractionState, ChatMessage,
    ChatReplyPayload, Conversation, CustomImageTransform, FaceOverlayTransform, PrivacyStatus,
    QuickAction, SavedCustomAvatar, ScreenContext, UsageSummary, VoiceDeviceInfo,
};
use security::credentials::CredentialVault;
use security::permissions::SafetyGuard;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use storage::Storage;
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use uuid::Uuid;

pub struct AppState {
    pub storage: Storage,
    pub vault: CredentialVault,
    pub guard: SafetyGuard,
    pub confirm_hub: ConfirmationHub,
    pub cancel_generation: Mutex<Arc<AtomicBool>>,
    pub avatar_state: Mutex<AvatarInteractionState>,
    pub privacy: Mutex<PrivacyStatus>,
    pub audio_recorder: windows_native::speech::NativeAudioRecorder,
    pub operator_ctx: Mutex<OperatorContext>,
    pub data_dir: PathBuf,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatStreamChunk {
    conversation_id: String,
    delta: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BubbleEvent {
    text: String,
    state: AvatarInteractionState,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NavigationEvent {
    target: String,
    tab: Option<String>,
    mode: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfirmationClearedEvent {
    task_id: String,
    approved: bool,
}

fn emit_avatar_state(app: &AppHandle, state: &AppState, next: AvatarInteractionState) {
    if let Ok(mut guard) = state.avatar_state.lock() {
        *guard = next.clone();
    }
    let _ = app.emit("skydesk://avatar-state", next);
}

fn emit_privacy(app: &AppHandle, state: &AppState) {
    if let Ok(p) = state.privacy.lock() {
        let _ = app.emit("skydesk://privacy", p.clone());
    }
}

fn open_or_focus_window(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let win = app
        .get_webview_window(label)
        .ok_or_else(|| format!("Window '{label}' not found"))?;
    if win.is_minimized().unwrap_or(false) {
        let _ = win.unminimize();
    }
    if !win.is_visible().unwrap_or(false) {
        let _ = win.show();
    }
    let _ = win.set_focus();
    Ok(win)
}

fn register_shortcuts(app: &AppHandle, settings: &AppSettings) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let shortcuts = [
        (settings.shortcuts.toggle_chat.clone(), "toggle_chat"),
        (settings.shortcuts.push_to_talk.clone(), "push_to_talk"),
        (settings.shortcuts.ask_screen.clone(), "ask_screen"),
        (settings.shortcuts.emergency_stop.clone(), "emergency_stop"),
        (settings.shortcuts.toggle_avatar.clone(), "toggle_avatar"),
    ];

    for (combo, action_id) in shortcuts {
        let trimmed = combo.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let action = action_id.to_string();
        let _ = gs.on_shortcut(trimmed.as_str(), move |app_handle, _shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            match action.as_str() {
                "toggle_chat" => {
                    if let Some(w) = app_handle.get_webview_window("chat") {
                        if w.is_visible().unwrap_or(false) {
                            let _ = w.hide();
                        } else {
                            let _ = open_or_focus_window(app_handle, "chat");
                        }
                    }
                }
                "push_to_talk" => {
                    let _ = app_handle.emit("skydesk://trigger-voice", ());
                }
                "ask_screen" => {
                    let _ = open_or_focus_window(app_handle, "chat");
                    let _ = app_handle.emit(
                        "skydesk://navigation",
                        NavigationEvent {
                            target: "chat".into(),
                            tab: None,
                            mode: Some("ask_screen".into()),
                        },
                    );
                }
                "emergency_stop" => {
                    let st = app_handle.state::<AppState>();
                    st.guard.trigger_emergency_stop();
                    st.confirm_hub.cancel_all();
                    windows_native::input::release_all_modifiers();
                    if let Ok(c) = st.cancel_generation.lock() {
                        c.store(true, Ordering::SeqCst);
                    }
                    if let Ok(mut p) = st.privacy.lock() {
                        p.emergency_stop_engaged = true;
                        p.screen_capture_active = false;
                        p.mic_active = false;
                    }
                    emit_privacy(app_handle, &st);
                    emit_avatar_state(app_handle, &st, AvatarInteractionState::Paused);
                    let _ = app_handle.emit(
                        "skydesk://confirmation-cleared",
                        ConfirmationClearedEvent {
                            task_id: String::new(),
                            approved: false,
                        },
                    );
                    let _ = app_handle.emit(
                        "skydesk://bubble",
                        BubbleEvent {
                            text: "Emergency stop engaged.".into(),
                            state: AvatarInteractionState::Paused,
                        },
                    );
                }
                "toggle_avatar" => {
                    if let Some(w) = app_handle.get_webview_window("avatar") {
                        if w.is_visible().unwrap_or(false) {
                            let _ = w.hide();
                        } else {
                            let _ = open_or_focus_window(app_handle, "avatar");
                        }
                    }
                }
                _ => {}
            }
        });
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let mut settings = state.storage.load_settings()?;
    // Prioritize Gemini when a Gemini API key exists and the active provider lacks a key
    let has_active_key = state
        .vault
        .get_key(&settings.ai.provider)
        .ok()
        .flatten()
        .is_some();
    if !has_active_key {
        if let Ok(Some(_)) = state.vault.get_key(&AiProviderKind::Gemini) {
            settings.ai.provider = AiProviderKind::Gemini;
            settings.ai.model = ai::model_config::resolve_gemini_model("");
            settings.voice.prefer_neural_tts = true;
            settings.voice.cloud_tts_enabled = true;
            let _ = state.storage.save_settings(&settings);
        }
    }
    Ok(settings)
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.storage.save_settings(&settings)?;

    if let Some(avatar_win) = app.get_webview_window("avatar") {
        let _ = avatar_win.set_always_on_top(settings.always_on_top);
        if settings.show_floating_avatar {
            let _ = avatar_win.show();
        } else {
            let _ = avatar_win.hide();
        }
    }

    // Apply autostart setting
    let autostart = app.autolaunch();
    if settings.start_with_windows {
        let _ = autostart.enable();
    } else {
        let _ = autostart.disable();
    }

    if let Ok(mut p) = state.privacy.lock() {
        p.cloud_disabled = settings.privacy.disable_cloud_processing;
        p.assistant_paused = settings.assistant_paused;
    }
    emit_privacy(&app, &state);

    if settings.assistant_paused {
        emit_avatar_state(&app, &state, AvatarInteractionState::Paused);
    } else {
        emit_avatar_state(&app, &state, AvatarInteractionState::Idle);
    }

    register_shortcuts(&app, &settings);
    let _ = app.emit("skydesk://settings-updated", settings.clone());
    Ok(settings)
}

#[tauri::command]
fn save_avatar_geometry(
    state: State<'_, AppState>,
    x: i32,
    y: i32,
    size: u32,
) -> Result<(), String> {
    let mut settings = state.storage.load_settings()?;
    if settings.remember_avatar_position {
        settings.avatar.pos_x = Some(x);
        settings.avatar.pos_y = Some(y);
    }
    settings.avatar.size = size.clamp(120, 420);
    state.storage.save_settings(&settings)
}

#[tauri::command]
fn set_avatar_state(
    app: AppHandle,
    state: State<'_, AppState>,
    interaction_state: AvatarInteractionState,
    bubble_text: Option<String>,
) {
    emit_avatar_state(&app, &state, interaction_state.clone());
    if let Some(text) = bubble_text {
        let _ = app.emit(
            "skydesk://bubble",
            BubbleEvent {
                text,
                state: interaction_state,
            },
        );
    }
}

#[tauri::command]
fn set_mic_active(app: AppHandle, state: State<'_, AppState>, active: bool) {
    if let Ok(mut p) = state.privacy.lock() {
        p.mic_active = active;
    }
    emit_privacy(&app, &state);
    if active {
        emit_avatar_state(&app, &state, AvatarInteractionState::Listening);
    } else {
        let paused = state
            .storage
            .load_settings()
            .map(|s| s.assistant_paused)
            .unwrap_or(false);
        emit_avatar_state(
            &app,
            &state,
            if paused {
                AvatarInteractionState::Paused
            } else {
                AvatarInteractionState::Idle
            },
        );
    }
}

#[tauri::command]
fn get_privacy_status(state: State<'_, AppState>) -> Result<PrivacyStatus, String> {
    state
        .privacy
        .lock()
        .map(|p| p.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_window(
    app: AppHandle,
    target: String,
    tab: Option<String>,
    mode: Option<String>,
) -> Result<(), String> {
    open_or_focus_window(&app, &target)?;
    let _ = app.emit(
        "skydesk://navigation",
        NavigationEvent { target, tab, mode },
    );
    Ok(())
}

#[tauri::command]
fn hide_avatar_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("avatar") {
        let _ = win.hide();
    }
    let mut settings = state.storage.load_settings()?;
    settings.show_floating_avatar = false;
    state.storage.save_settings(&settings)?;
    let _ = app.emit("skydesk://settings-updated", settings);
    Ok(())
}

#[tauri::command]
fn handle_menu_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<(), String> {
    match action.as_str() {
        "open_chat" => open_window(app, "chat".into(), None, None),
        "start_voice" => {
            open_window(app.clone(), "chat".into(), None, Some("voice".into()))?;
            let _ = app.emit("skydesk://trigger-voice", ());
            Ok(())
        }
        "ask_screen" => open_window(app, "chat".into(), None, Some("ask_screen".into())),
        "control_computer" => open_window(app, "chat".into(), None, Some("computer_control".into())),
        "quick_actions" => open_window(app, "chat".into(), Some("quick_actions".into()), None),
        "conversation_history" => open_window(app, "chat".into(), Some("history".into()), None),
        "change_avatar" => open_window(app, "settings".into(), Some("avatar".into()), None),
        "voice_settings" => open_window(app, "settings".into(), Some("voice".into()), None),
        "ai_provider_settings" => open_window(app, "settings".into(), Some("ai".into()), None),
        "automation_permissions" => open_window(app, "settings".into(), Some("control".into()), None),
        "keyboard_shortcuts" => open_window(app, "settings".into(), Some("shortcuts".into()), None),
        "toggle_startup" => {
            let mut settings = state.storage.load_settings()?;
            settings.start_with_windows = !settings.start_with_windows;
            save_settings(app, state, settings)?;
            Ok(())
        }
        "pause_assistant" => {
            let mut settings = state.storage.load_settings()?;
            settings.assistant_paused = !settings.assistant_paused;
            save_settings(app, state, settings)?;
            Ok(())
        }
        "hide_avatar" => hide_avatar_window(app, state),
        "exit_app" => {
            state.guard.trigger_emergency_stop();
            app.exit(0);
            Ok(())
        }
        _ => Err(format!("Unknown menu action: {action}")),
    }
}

#[tauri::command]
fn show_native_context_menu(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let settings = state.storage.load_settings().unwrap_or_default();
    let win = app
        .get_webview_window("avatar")
        .ok_or_else(|| "Avatar window missing".to_string())?;

    let m1 = MenuItemBuilder::with_id("open_chat", "Open Chat").build(&app).map_err(|e| e.to_string())?;
    let m2 = MenuItemBuilder::with_id("start_voice", "Start Voice Conversation").build(&app).map_err(|e| e.to_string())?;
    let m3 = MenuItemBuilder::with_id("ask_screen", "Ask About My Screen").build(&app).map_err(|e| e.to_string())?;
    let m4 = MenuItemBuilder::with_id("control_computer", "Control My Computer").build(&app).map_err(|e| e.to_string())?;
    let m5 = MenuItemBuilder::with_id("quick_actions", "Quick Actions").build(&app).map_err(|e| e.to_string())?;
    let m6 = MenuItemBuilder::with_id("conversation_history", "Conversation History").build(&app).map_err(|e| e.to_string())?;
    let sep1 = PredefinedMenuItem::separator(&app).map_err(|e| e.to_string())?;
    let m7 = MenuItemBuilder::with_id("change_avatar", "Change Avatar").build(&app).map_err(|e| e.to_string())?;
    let m8 = MenuItemBuilder::with_id("voice_settings", "Voice and Language Settings").build(&app).map_err(|e| e.to_string())?;
    let m9 = MenuItemBuilder::with_id("ai_provider_settings", "AI Provider Settings").build(&app).map_err(|e| e.to_string())?;
    let m10 = MenuItemBuilder::with_id("automation_permissions", "Automation Permissions").build(&app).map_err(|e| e.to_string())?;
    let m11 = MenuItemBuilder::with_id("keyboard_shortcuts", "Keyboard Shortcuts").build(&app).map_err(|e| e.to_string())?;
    let sep2 = PredefinedMenuItem::separator(&app).map_err(|e| e.to_string())?;
    let m12 = CheckMenuItemBuilder::with_id("toggle_startup", "Launch at Windows Startup")
        .checked(settings.start_with_windows)
        .build(&app)
        .map_err(|e| e.to_string())?;
    let m13 = CheckMenuItemBuilder::with_id("pause_assistant", "Pause Assistant")
        .checked(settings.assistant_paused)
        .build(&app)
        .map_err(|e| e.to_string())?;
    let m14 = MenuItemBuilder::with_id("hide_avatar", "Hide Avatar").build(&app).map_err(|e| e.to_string())?;
    let m15 = MenuItemBuilder::with_id("exit_app", "Exit Application").build(&app).map_err(|e| e.to_string())?;

    let menu = MenuBuilder::new(&app)
        .items(&[
            &m1, &m2, &m3, &m4, &m5, &m6, &sep1, &m7, &m8, &m9, &m10, &m11, &sep2, &m12, &m13,
            &m14, &m15,
        ])
        .build()
        .map_err(|e| e.to_string())?;

    win.popup_menu(&menu).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_conversations(state: State<'_, AppState>) -> Result<Vec<Conversation>, String> {
    let _ = state.storage.ensure_default_conversation()?;
    state.storage.list_conversations()
}

#[tauri::command]
fn create_conversation(
    state: State<'_, AppState>,
    title: Option<String>,
) -> Result<Conversation, String> {
    state.storage.create_conversation(title)
}

#[tauri::command]
fn get_messages(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<Vec<ChatMessage>, String> {
    state.storage.get_messages(&conversation_id)
}

#[tauri::command]
fn clear_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<(), String> {
    state.storage.clear_conversation(&conversation_id)
}

#[tauri::command]
fn delete_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<(), String> {
    state.storage.delete_conversation(&conversation_id)
}

#[tauri::command]
fn clear_all_history(state: State<'_, AppState>) -> Result<(), String> {
    state.storage.clear_all_history()
}

#[tauri::command]
async fn capture_screen_context(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScreenContext, String> {
    let settings = state.storage.load_settings()?;
    if !settings.control.allow_screenshot {
        return Err("Screenshot permission is disabled in Settings -> Computer Control.".into());
    }
    if let Ok(mut p) = state.privacy.lock() {
        p.screen_capture_active = true;
    }
    emit_privacy(&app, &state);

    let priv_mode = settings.control.private_capture_mode;
    let priv_apps = settings.control.private_capture_apps.clone();
    let lw = settings.lightweight_mode;
    let result = tokio::task::spawn_blocking(move || {
        windows_native::capture::capture_screen_with_options(priv_mode, &priv_apps, lw)
    })
    .await
    .map_err(|e| format!("Capture worker failed: {e}"))?;

    if let Ok(mut p) = state.privacy.lock() {
        p.screen_capture_active = false;
    }
    emit_privacy(&app, &state);
    result
}

#[tauri::command]
fn stop_generation(app: AppHandle, state: State<'_, AppState>) {
    if let Ok(flag) = state.cancel_generation.lock() {
        flag.store(true, Ordering::SeqCst);
    }
    state.guard.trigger_emergency_stop();
    state.confirm_hub.cancel_all();
    windows_native::input::release_all_modifiers();
    let _ = app.emit(
        "skydesk://confirmation-cleared",
        ConfirmationClearedEvent {
            task_id: String::new(),
            approved: false,
        },
    );
    emit_avatar_state(&app, &state, AvatarInteractionState::Idle);
}

#[tauri::command]
fn trigger_emergency_stop(app: AppHandle, state: State<'_, AppState>) {
    state.guard.trigger_emergency_stop();
    state.confirm_hub.cancel_all();
    windows_native::input::release_all_modifiers();
    if let Ok(flag) = state.cancel_generation.lock() {
        flag.store(true, Ordering::SeqCst);
    }
    if let Ok(mut p) = state.privacy.lock() {
        p.emergency_stop_engaged = true;
        p.screen_capture_active = false;
        p.mic_active = false;
    }
    emit_privacy(&app, &state);
    emit_avatar_state(&app, &state, AvatarInteractionState::Paused);
    let _ = app.emit(
        "skydesk://confirmation-cleared",
        ConfirmationClearedEvent {
            task_id: String::new(),
            approved: false,
        },
    );
    let _ = app.emit(
        "skydesk://bubble",
        BubbleEvent {
            text: "Emergency stop triggered.".into(),
            state: AvatarInteractionState::Paused,
        },
    );
}

#[tauri::command]
fn reset_emergency_stop(app: AppHandle, state: State<'_, AppState>) {
    state.guard.reset_emergency_stop();
    if let Ok(mut p) = state.privacy.lock() {
        p.emergency_stop_engaged = false;
    }
    emit_privacy(&app, &state);
    emit_avatar_state(&app, &state, AvatarInteractionState::Idle);
}

#[tauri::command]
fn resolve_confirmation(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    approved: bool,
) {
    if task_id.trim().is_empty() {
        state.confirm_hub.resolve_latest(approved);
    } else {
        state.confirm_hub.resolve(&task_id, approved);
    }
    let _ = app.emit(
        "skydesk://confirmation-cleared",
        ConfirmationClearedEvent { task_id, approved },
    );
}

#[tauri::command]
fn get_pending_confirmation(state: State<'_, AppState>) -> Option<PendingConfirmationInfo> {
    state.confirm_hub.active_pending()
}

#[tauri::command]
async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    conversation_id: String,
    prompt: String,
    source_mode: String,
    include_screen: bool,
    computer_control_mode: bool,
) -> Result<ChatReplyPayload, String> {
    let settings = state.storage.load_settings()?;
    if settings.assistant_paused {
        return Err("SKYDESK is currently paused. Unpause from the avatar context menu or Settings.".into());
    }

    // If a confirmation prompt is currently awaiting user approval (chat/voice), answer it directly
    if let Some(pending) = state.confirm_hub.active_pending() {
        if let Some(approved) = security::permissions::parse_confirmation_reply(&prompt) {
            state.confirm_hub.resolve(&pending.task_id, approved);
            let _ = app.emit(
                "skydesk://confirmation-cleared",
                ConfirmationClearedEvent {
                    task_id: pending.task_id,
                    approved,
                },
            );
            let reply_text = if approved {
                "Confirmed. Proceeding with the action.".to_string()
            } else {
                "Cancelled. No files were changed.".to_string()
            };
            let user_msg = ChatMessage {
                id: Uuid::new_v4().to_string(),
                conversation_id: conversation_id.clone(),
                role: "user".into(),
                content: prompt,
                timestamp: Utc::now().to_rfc3339(),
                source_mode: source_mode.clone(),
                execution_tier: None,
                tokens_used: 0,
                has_screenshot: false,
            };
            let assistant_msg = ChatMessage {
                id: Uuid::new_v4().to_string(),
                conversation_id: conversation_id.clone(),
                role: "assistant".into(),
                content: reply_text.clone(),
                timestamp: Utc::now().to_rfc3339(),
                source_mode,
                execution_tier: Some("level1_local".into()),
                tokens_used: 0,
                has_screenshot: false,
            };
            return Ok(ChatReplyPayload {
                conversation_id,
                user_message: user_msg,
                assistant_message: assistant_msg,
                spoken_summary: reply_text,
                execution_tier: "level1_local".into(),
            });
        }
    }

    // Strict OS system-file / protected-path pre-flight check before any local or AI processing
    if let Err(err) = state.guard.validate_prompt_paths(&prompt) {
        emit_avatar_state(&app, &state, AvatarInteractionState::Error);
        let _ = app.emit(
            "skydesk://bubble",
            BubbleEvent {
                text: err.clone(),
                state: AvatarInteractionState::Error,
            },
        );
        return Err(err);
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = state.cancel_generation.lock() {
        *guard = cancel_flag.clone();
    }
    state.guard.reset_emergency_stop();
    if let Ok(mut p) = state.privacy.lock() {
        p.emergency_stop_engaged = false;
    }
    emit_privacy(&app, &state);

    let history = state.storage.get_messages(&conversation_id)?;
    let user_msg = ChatMessage {
        id: Uuid::new_v4().to_string(),
        conversation_id: conversation_id.clone(),
        role: "user".into(),
        content: prompt.clone(),
        timestamp: Utc::now().to_rfc3339(),
        source_mode: source_mode.clone(),
        execution_tier: None,
        tokens_used: 0,
        has_screenshot: include_screen,
    };
    state
        .storage
        .append_message(&user_msg, settings.privacy.store_conversations_locally)?;

    emit_avatar_state(&app, &state, AvatarInteractionState::Thinking);

    let op_snapshot = state
        .operator_ctx
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();

    let norm_prompt = ai::level1::normalize_for_intent(&prompt);
    let parsed_local = ai::level1::parse_local_command(&prompt);
    let is_direct_local = parsed_local.is_some();
    let lower_prompt = norm_prompt.to_lowercase();
    let is_pure_question = lower_prompt.trim_start().starts_with("what ")
        || lower_prompt.trim_start().starts_with("who ")
        || lower_prompt.trim_start().starts_with("why ")
        || lower_prompt.trim_start().starts_with("when ")
        || lower_prompt.trim_start().starts_with("where ")
        || lower_prompt.trim_start().starts_with("explain ")
        || lower_prompt.trim_start().starts_with("tell me ")
        || lower_prompt.trim_start().starts_with("summarize ")
        || lower_prompt.trim_start().starts_with("read ")
        || lower_prompt.trim_start().starts_with("how does ")
        || lower_prompt.trim_start().starts_with("how do ");
    let has_action_context = [
        "open", "close", "rename", "delete", "remove", "trash", "folder", "file", "desktop",
        "home", "downloads", "documents", "drive", "window", "notepad", "editor", "chrome",
        "firefox", "edge", "browser", "figma", "terminal", "vscode", "vs code", "project",
    ]
    .iter()
    .any(|ctx| lower_prompt.contains(ctx));
    let has_action_verb = [
        "open ",
        "launch ",
        "start ",
        "close ",
        "rename ",
        "delete ",
        "remove ",
        "trash ",
        "erase ",
        "create folder",
        "make folder",
        "click ",
        "double click",
        "right click",
        "move mouse",
        "move the mouse",
        "move cursor",
        "hover ",
        "point to ",
        "select ",
        "highlight ",
        "find ",
        "load ",
        "fill the ",
        "fill out ",
        "fill form",
        "type in ",
        "enter in ",
        "enter text",
        "and type",
        "and enter",
        "and write",
        "type:",
        "new tab",
        "open tab",
        "new window",
        "in firefox",
        "in chrome",
        "in notepad",
        "from desktop",
        "on desktop",
        "in desktop",
        "from home",
        "in home",
        "from downloads",
        "in downloads",
        "switch to ",
        "minimize ",
        "maximize ",
        "scroll ",
        "drag ",
        "first result",
        "second result",
        "second folder",
        "selected folder",
    ]
    .iter()
    .any(|kw| lower_prompt.contains(kw))
        || (has_action_context && (lower_prompt.contains("type ") || lower_prompt.contains("write ")));
    let has_followup_ref = !is_direct_local
        && op_snapshot.last_app.is_some()
        && [" it", " that", " same window", " selected"]
            .iter()
            .any(|kw| lower_prompt.contains(kw));
    let inferred_control =
        computer_control_mode || (!is_pure_question && (has_action_verb || has_followup_ref));

    let auto_screen_query = !inferred_control
        && !is_direct_local
        && [
            "on screen",
            "on my screen",
            "displayed",
            "what is typed",
            "what did i type",
            "what i typed",
            "what is written",
            "what's written",
            "what's typed",
            "read what",
            "read this",
            "check what",
            "this error",
            "this page",
            "this window",
            "explain this",
            "summarize this",
            "desktop items",
            "on my desktop",
        ]
        .iter()
        .any(|kw| lower_prompt.contains(kw));
    let force_desktop_capture = computer_use::agent::mentions_desktop_target(&norm_prompt);

    // On-demand screen capture when Ask Screen is active OR query clearly asks about screen/typed content
    let mut screen_ctx: Option<ScreenContext> = None;
    if include_screen || (auto_screen_query && settings.control.allow_screenshot) {
        if !settings.control.allow_screenshot {
            emit_avatar_state(&app, &state, AvatarInteractionState::Error);
            return Err("Screenshot permission is disabled in Settings -> Computer Control.".into());
        }
        if let Ok(mut p) = state.privacy.lock() {
            p.screen_capture_active = true;
        }
        emit_privacy(&app, &state);
        let priv_mode = settings.control.private_capture_mode;
        let priv_apps = settings.control.private_capture_apps.clone();
        let lw = settings.lightweight_mode;
        screen_ctx = Some(
            tokio::task::spawn_blocking(move || {
                windows_native::capture::capture_screen_with_goal(
                    priv_mode,
                    &priv_apps,
                    lw,
                    force_desktop_capture,
                )
            })
            .await
            .map_err(|e| format!("Capture worker failed: {e}"))??,
        );
        if let Ok(mut p) = state.privacy.lock() {
            p.screen_capture_active = false;
        }
        emit_privacy(&app, &state);
    }

    // Level 1 local execution (with dry-run + mandatory Delete/Rename Chat/Voice/Click confirmation)
    let level1_outcome = if !include_screen && !computer_control_mode {
        if let Some(cmd) = parsed_local {
            if settings.control.dry_run_mode {
                if let Some(sim_reply) = ai::level1::describe_dry_run_command(&cmd) {
                    Some(Ok(ai::level1::Level1Result {
                        reply: sim_reply,
                        ui_signal: None,
                    }))
                } else {
                    let s = settings.clone();
                    let g = state.guard.clone();
                    let b = op_snapshot.last_app.clone();
                    let f = op_snapshot.last_folder.clone();
                    let exec_res = tokio::task::spawn_blocking(move || {
                        ai::level1::execute_confirmed_local_command(
                            cmd,
                            &s,
                            &g,
                            b.as_deref(),
                            f.as_deref(),
                        )
                    })
                    .await
                    .map_err(|e| format!("Local command worker failed: {e}"))?;
                    Some(exec_res)
                }
            } else {
                let inspect_cmd = cmd.clone();
                let confirm_info_res = tokio::task::spawn_blocking(move || {
                    ai::level1::inspect_local_confirmation(&inspect_cmd)
                })
                .await
                .map_err(|e| format!("Path validation worker failed: {e}"))?;

                match confirm_info_res {
                    Err(err_msg) => Some(Err(err_msg)),
                    Ok(Some(pending_confirm)) => {
                        let task_id = Uuid::new_v4().to_string();
                        let step_ev = models::ComputerUseStepEvent {
                            task_id: task_id.clone(),
                            step_index: 0,
                            phase: "awaiting_confirmation".into(),
                            summary: pending_confirm.prompt_text.clone(),
                            detail: Some(pending_confirm.detail.clone()),
                            requires_confirmation: true,
                            confirmation_reason: Some(pending_confirm.prompt_text.clone()),
                        };
                        let _ = app.emit("skydesk://computer-use-step", step_ev);
                        let _ = app.emit(
                            "skydesk://confirmation-requested",
                            PendingConfirmationInfo {
                                task_id: task_id.clone(),
                                action_kind: pending_confirm.action_kind.clone(),
                                summary: pending_confirm.prompt_text.clone(),
                                detail: Some(pending_confirm.detail.clone()),
                            },
                        );
                        let _ = app.emit(
                            "skydesk://bubble",
                            BubbleEvent {
                                text: pending_confirm.prompt_text.clone(),
                                state: AvatarInteractionState::Speaking,
                            },
                        );
                        emit_avatar_state(&app, &state, AvatarInteractionState::Idle);

                        let approved = state
                            .confirm_hub
                            .wait_for_decision_with_info(
                                PendingConfirmationInfo {
                                    task_id: task_id.clone(),
                                    action_kind: pending_confirm.action_kind,
                                    summary: pending_confirm.prompt_text,
                                    detail: Some(pending_confirm.detail),
                                },
                                &state.guard,
                            )
                            .await?;

                        let _ = app.emit(
                            "skydesk://confirmation-cleared",
                            ConfirmationClearedEvent {
                                task_id: task_id.clone(),
                                approved,
                            },
                        );

                        if !approved {
                            let _ = app.emit(
                                "skydesk://computer-use-step",
                                models::ComputerUseStepEvent {
                                    task_id,
                                    step_index: 0,
                                    phase: "stopped".into(),
                                    summary: "User cancelled operation.".into(),
                                    detail: None,
                                    requires_confirmation: false,
                                    confirmation_reason: None,
                                },
                            );
                            Some(Ok(ai::level1::Level1Result {
                                reply: "Cancelled. No files or folders were changed.".into(),
                                ui_signal: None,
                            }))
                        } else {
                            let s = settings.clone();
                            let g = state.guard.clone();
                            let b = op_snapshot.last_app.clone();
                            let f = op_snapshot.last_folder.clone();
                            let exec_res = tokio::task::spawn_blocking(move || {
                                ai::level1::execute_confirmed_local_command(
                                    cmd,
                                    &s,
                                    &g,
                                    b.as_deref(),
                                    f.as_deref(),
                                )
                            })
                            .await
                            .map_err(|e| format!("Local command worker failed: {e}"))?;
                            Some(exec_res)
                        }
                    }
                    Ok(None) => {
                        let s = settings.clone();
                        let g = state.guard.clone();
                        let b = op_snapshot.last_app.clone();
                        let f = op_snapshot.last_folder.clone();
                        let exec_res = tokio::task::spawn_blocking(move || {
                            ai::level1::execute_confirmed_local_command(
                                cmd,
                                &s,
                                &g,
                                b.as_deref(),
                                f.as_deref(),
                            )
                        })
                        .await
                        .map_err(|e| format!("Local command worker failed: {e}"))?;
                        Some(exec_res)
                    }
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    let (reply_text, reply_tier, tokens_used) = if let Some(res) = level1_outcome {
        match res {
            Ok(local) => {
                if let Ok(mut ctx) = state.operator_ctx.lock() {
                    ctx.record_turn(&prompt, &local.reply);
                }
                if let Some(sig) = local.ui_signal {
                    match sig {
                        LocalUiSignal::OpenSettings(tab) => {
                            let _ = open_window(app.clone(), "settings".into(), Some(tab), None);
                        }
                        LocalUiSignal::OpenHistory => {
                            let _ = app.emit(
                                "skydesk://navigation",
                                NavigationEvent {
                                    target: "chat".into(),
                                    tab: Some("history".into()),
                                    mode: None,
                                },
                            );
                        }
                        LocalUiSignal::NewChat => {
                            let _ = app.emit(
                                "skydesk://navigation",
                                NavigationEvent {
                                    target: "chat".into(),
                                    tab: None,
                                    mode: Some("new_chat".into()),
                                },
                            );
                        }
                        LocalUiSignal::TakeScreenshot => {
                            let _ = capture_screen_context(app.clone(), state.clone()).await;
                        }
                        LocalUiSignal::PauseAssistant => {
                            let mut updated = settings.clone();
                            updated.assistant_paused = true;
                            let _ = state.storage.save_settings(&updated);
                            emit_avatar_state(&app, &state, AvatarInteractionState::Paused);
                        }
                        LocalUiSignal::HideAvatar => {
                            let _ = hide_avatar_window(app.clone(), state.clone());
                        }
                    }
                }
                let _ = app.emit(
                    "skydesk://chat-stream",
                    ChatStreamChunk {
                        conversation_id: conversation_id.clone(),
                        delta: local.reply.clone(),
                    },
                );
                let _ = state.storage.record_usage("level1_local", 0);
                (local.reply, "level1_local".to_string(), 0u64)
            }
            Err(e) => {
                emit_avatar_state(&app, &state, AvatarInteractionState::Error);
                let _ = app.emit(
                    "skydesk://bubble",
                    BubbleEvent {
                        text: e.clone(),
                        state: AvatarInteractionState::Error,
                    },
                );
                return Err(e);
            }
        }
    } else if inferred_control && !is_direct_local {
        let res = run_computer_use_task(
            &prompt,
            &history,
            &op_snapshot,
            &settings,
            &state.storage,
            &state.vault,
            &state.guard,
            &state.confirm_hub,
            cancel_flag.clone(),
            |step_ev| {
                if step_ev.requires_confirmation {
                    let msg = step_ev
                        .confirmation_reason
                        .clone()
                        .unwrap_or_else(|| step_ev.summary.clone());
                    let _ = app.emit(
                        "skydesk://confirmation-requested",
                        PendingConfirmationInfo {
                            task_id: step_ev.task_id.clone(),
                            action_kind: "computer_use".into(),
                            summary: msg.clone(),
                            detail: step_ev.detail.clone(),
                        },
                    );
                    let _ = app.emit(
                        "skydesk://bubble",
                        BubbleEvent {
                            text: msg,
                            state: AvatarInteractionState::Speaking,
                        },
                    );
                }
                let _ = app.emit("skydesk://computer-use-step", step_ev);
            },
        )
        .await;

        let _ = app.emit(
            "skydesk://confirmation-cleared",
            ConfirmationClearedEvent {
                task_id: String::new(),
                approved: false,
            },
        );

        match res {
            Ok((summary, toks)) => {
                if let Ok(mut ctx) = state.operator_ctx.lock() {
                    ctx.record_turn(&prompt, &summary);
                }
                let _ = app.emit(
                    "skydesk://chat-stream",
                    ChatStreamChunk {
                        conversation_id: conversation_id.clone(),
                        delta: summary.clone(),
                    },
                );
                (summary, "level3_cloud".to_string(), toks)
            }
            Err(e) => {
                emit_avatar_state(&app, &state, AvatarInteractionState::Error);
                let _ = app.emit(
                    "skydesk://bubble",
                    BubbleEvent {
                        text: e.clone(),
                        state: AvatarInteractionState::Error,
                    },
                );
                return Err(e);
            }
        }
    } else {
        let res = route_chat_request(
            &prompt,
            history,
            screen_ctx,
            &settings,
            &state.storage,
            &state.vault,
            &state.guard,
            cancel_flag.clone(),
            |delta| {
                let _ = app.emit(
                    "skydesk://chat-stream",
                    ChatStreamChunk {
                        conversation_id: conversation_id.clone(),
                        delta: delta.to_string(),
                    },
                );
            },
        )
        .await;

        match res {
            Ok(routed) => {
                if let Some(sig) = routed.ui_signal {
                    match sig {
                        LocalUiSignal::OpenSettings(tab) => {
                            let _ = open_window(app.clone(), "settings".into(), Some(tab), None);
                        }
                        LocalUiSignal::OpenHistory => {
                            let _ = open_window(app.clone(), "chat".into(), Some("history".into()), None);
                        }
                        LocalUiSignal::NewChat => {
                            let _ = app.emit(
                                "skydesk://navigation",
                                NavigationEvent {
                                    target: "chat".into(),
                                    tab: None,
                                    mode: Some("new_chat".into()),
                                },
                            );
                        }
                        LocalUiSignal::TakeScreenshot => {
                            let _ = capture_screen_context(app.clone(), state.clone()).await;
                        }
                        LocalUiSignal::PauseAssistant => {
                            let mut updated = settings.clone();
                            updated.assistant_paused = true;
                            let _ = save_settings(app.clone(), state.clone(), updated);
                        }
                        LocalUiSignal::HideAvatar => {
                            let _ = hide_avatar_window(app.clone(), state.clone());
                        }
                    }
                }
                (routed.text, routed.tier, routed.tokens_used)
            }
            Err(e) => {
                emit_avatar_state(&app, &state, AvatarInteractionState::Error);
                let _ = app.emit(
                    "skydesk://bubble",
                    BubbleEvent {
                        text: e.clone(),
                        state: AvatarInteractionState::Error,
                    },
                );
                return Err(e);
            }
        }
    };

    let assistant_msg = ChatMessage {
        id: Uuid::new_v4().to_string(),
        conversation_id: conversation_id.clone(),
        role: "assistant".into(),
        content: reply_text.clone(),
        timestamp: Utc::now().to_rfc3339(),
        source_mode,
        execution_tier: Some(reply_tier.clone()),
        tokens_used,
        has_screenshot: false,
    };
    state
        .storage
        .append_message(&assistant_msg, settings.privacy.store_conversations_locally)?;

    let spoken_summary: String = reply_text.chars().take(180).collect();
    let _ = app.emit(
        "skydesk://bubble",
        BubbleEvent {
            text: if reply_text.chars().count() > 140 {
                format!("{}…", reply_text.chars().take(140).collect::<String>())
            } else {
                reply_text.clone()
            },
            state: AvatarInteractionState::Speaking,
        },
    );
    emit_avatar_state(&app, &state, AvatarInteractionState::Idle);

    Ok(ChatReplyPayload {
        conversation_id,
        user_message: user_msg,
        assistant_message: assistant_msg,
        spoken_summary,
        execution_tier: reply_tier,
    })
}

#[tauri::command]
fn list_quick_actions(state: State<'_, AppState>) -> Result<Vec<QuickAction>, String> {
    state.storage.list_quick_actions()
}

#[tauri::command]
fn save_quick_action(
    state: State<'_, AppState>,
    action: QuickAction,
) -> Result<QuickAction, String> {
    state.storage.save_quick_action(&action)
}

#[tauri::command]
fn delete_quick_action(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.storage.delete_quick_action(&id)
}

#[tauri::command]
fn mark_quick_action_used(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.storage.increment_quick_action_usage(&id)
}

#[tauri::command]
fn get_usage_summary(state: State<'_, AppState>) -> Result<UsageSummary, String> {
    let settings = state.storage.load_settings()?;
    state.storage.get_usage_summary(settings.ai.daily_token_limit)
}

#[tauri::command]
fn clear_response_cache(state: State<'_, AppState>) -> Result<(), String> {
    state.storage.clear_cache()
}

#[tauri::command]
fn set_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    provider: AiProviderKind,
    api_key: String,
) -> Result<ApiKeyStatus, String> {
    let res = state.vault.set_key(&provider, &api_key)?;
    if provider == AiProviderKind::Gemini {
        if let Ok(mut settings) = state.storage.load_settings() {
            settings.ai.provider = AiProviderKind::Gemini;
            if settings.ai.model.trim().is_empty()
                || !settings.ai.model.to_lowercase().contains("gemini")
            {
                settings.ai.model = ai::model_config::resolve_gemini_model("");
            }
            settings.voice.prefer_neural_tts = true;
            settings.voice.cloud_tts_enabled = true;
            if state.storage.save_settings(&settings).is_ok() {
                let _ = app.emit("skydesk://settings-updated", settings);
            }
        }
    }
    Ok(res)
}

#[tauri::command]
fn clear_api_key(
    state: State<'_, AppState>,
    provider: AiProviderKind,
) -> Result<ApiKeyStatus, String> {
    state.vault.clear_key(&provider)
}

#[tauri::command]
fn get_api_key_status(
    state: State<'_, AppState>,
    provider: AiProviderKind,
) -> ApiKeyStatus {
    state.vault.status(&provider)
}

#[tauri::command]
async fn probe_local_llm(endpoint: String, backend: String) -> Result<Vec<String>, String> {
    ai::providers::probe_local_models(&endpoint, &backend).await
}

#[tauri::command]
fn list_system_voices() -> Vec<VoiceDeviceInfo> {
    windows_native::speech::list_system_voices()
}

#[tauri::command]
fn get_cursor_position() -> Option<(i32, i32)> {
    windows_native::input::get_cursor_position()
}

#[tauri::command]
async fn speak_native_tts(text: String, voice_name: String, rate: f32) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        windows_native::speech::speak_offline_native(&text, &voice_name, rate)
    })
    .await
    .map_err(|e| format!("TTS task failed: {e}"))?
}

#[tauri::command]
async fn synthesize_speech_wav(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    voice_name: String,
    rate: f32,
) -> Result<String, String> {
    let settings = state.storage.load_settings().unwrap_or_default();
    if !settings.privacy.disable_cloud_processing
        && (settings.voice.prefer_neural_tts || settings.voice.cloud_tts_enabled)
    {
        if let Ok(Some(api_key)) = state.vault.get_key(&AiProviderKind::Gemini) {
            match ai::providers::synthesize_gemini_tts_wav(
                &api_key,
                &text,
                &settings.voice.neural_voice_name,
            )
            .await
            {
                Ok(b64) => return Ok(b64),
                Err(err) => {
                    log::warn!("Neural Gemini TTS failed, falling back to offline TTS: {err}");
                    if err.contains("429") || err.contains("RESOURCE_EXHAUSTED") {
                        let _ = app.emit(
                            "skydesk://bubble",
                            BubbleEvent {
                                text: "Gemini voice quota reached; using offline voice temporarily.".into(),
                                state: AvatarInteractionState::Speaking,
                            },
                        );
                    }
                }
            }
        }
    }

    tokio::task::spawn_blocking(move || {
        windows_native::speech::synthesize_speech_wav_base64(&text, &voice_name, rate)
    })
    .await
    .map_err(|e| format!("TTS synthesis task failed: {e}"))?
}

#[tauri::command]
fn stop_native_tts() {
    windows_native::speech::stop_offline_native();
}

#[tauri::command]
fn start_native_mic_capture(state: State<'_, AppState>) -> Result<(), String> {
    state.audio_recorder.start()
}

#[tauri::command]
fn stop_native_mic_capture(state: State<'_, AppState>) -> Result<String, String> {
    state.audio_recorder.stop_and_encode_base64()
}

#[tauri::command]
async fn transcribe_voice_audio(
    state: State<'_, AppState>,
    audio_base64_wav: String,
) -> Result<String, String> {
    let settings = state.storage.load_settings()?;
    if settings.privacy.disable_cloud_processing {
        return Err("Cloud AI processing is disabled; speech-to-text audio transcription requires either Web SpeechRecognition or Cloud Gemini.".into());
    }
    let api_key = state
        .vault
        .get_key(&AiProviderKind::Gemini)?
        .ok_or_else(|| "Save a Google Gemini API key in Settings -> AI Provider to transcribe microphone recordings on Linux.".to_string())?;
    ai::providers::transcribe_voice_audio(
        &settings.ai,
        &api_key,
        &audio_base64_wav,
        &settings.voice.language,
    )
    .await
}

#[tauri::command]
fn import_custom_avatar(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<String, String> {
    let src = PathBuf::from(&source_path);
    if !src.exists() {
        return Err("Selected avatar image file does not exist.".into());
    }
    let bytes = std::fs::read(&src).map_err(|e| format!("Failed to read avatar file: {e}"))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Custom avatar image must be smaller than 8 MB.".into());
    }
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png")
        .to_lowercase();
    let mime = match ext.as_str() {
        "gif" => "image/gif",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "image/png",
    };
    let avatars_dir = state.data_dir.join("avatars");
    std::fs::create_dir_all(&avatars_dir).map_err(|e| e.to_string())?;
    let dest = avatars_dir.join(format!("custom_avatar.{ext}"));
    std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

#[tauri::command]
fn save_custom_avatar_preset(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    image_data_url: String,
    custom_image_transform: CustomImageTransform,
    face_overlay_transform: FaceOverlayTransform,
) -> Result<SavedCustomAvatar, String> {
    let avatars_dir = state.data_dir.join("avatars");
    std::fs::create_dir_all(&avatars_dir).map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let clean_name = if name.trim().is_empty() {
        format!("Custom Avatar {}", &id[..4])
    } else {
        name.trim().to_string()
    };

    let (ext, raw_bytes) = if let Some((header, b64)) = image_data_url.split_once(";base64,") {
        let ext = if header.contains("gif") {
            "gif"
        } else if header.contains("webp") {
            "webp"
        } else if header.contains("jpeg") || header.contains("jpg") {
            "jpg"
        } else {
            "png"
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| format!("Invalid avatar image data: {e}"))?;
        (ext, bytes)
    } else {
        return Err("Invalid avatar image data URL.".into());
    };

    let img_path = avatars_dir.join(format!("{id}.{ext}"));
    std::fs::write(&img_path, &raw_bytes)
        .map_err(|e| format!("Failed to store avatar image: {e}"))?;

    let entry = SavedCustomAvatar {
        id: id.clone(),
        name: clean_name,
        image_path: img_path.display().to_string(),
        image_data_url,
        custom_image_transform,
        face_overlay_transform,
        created_at: Utc::now().to_rfc3339(),
    };
    let meta_path = avatars_dir.join(format!("{id}.json"));
    let meta_json = serde_json::to_string_pretty(&entry).map_err(|e| e.to_string())?;
    std::fs::write(&meta_path, &meta_json)
        .map_err(|e| format!("Failed to save avatar metadata: {e}"))?;

    // Mirror into repo-local `avatars/` when running from source so avatars can be committed to Git
    if let Some(repo_avatars) = repo_avatars_dir() {
        let _ = std::fs::create_dir_all(&repo_avatars);
        let _ = std::fs::write(repo_avatars.join(format!("{id}.{ext}")), &raw_bytes);
        let _ = std::fs::write(repo_avatars.join(format!("{id}.json")), &meta_json);
    }

    let _ = app.emit("skydesk://avatars-updated", ());
    Ok(entry)
}

fn repo_avatars_dir() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let direct = cwd.join("avatars");
        if direct.is_dir() {
            return Some(direct);
        }
        if let Some(parent) = cwd.parent() {
            let up = parent.join("avatars");
            if up.is_dir() {
                return Some(up);
            }
        }
    }
    None
}

#[tauri::command]
async fn list_custom_avatar_presets(
    state: State<'_, AppState>,
) -> Result<Vec<SavedCustomAvatar>, String> {
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let mut dirs = vec![data_dir.join("avatars")];
        if let Some(repo_dir) = repo_avatars_dir() {
            if !dirs.contains(&repo_dir) {
                dirs.push(repo_dir);
            }
        }

        let mut items = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        for dir in dirs {
            if !dir.exists() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        if let Ok(parsed) = serde_json::from_str::<SavedCustomAvatar>(&raw) {
                            if seen_ids.insert(parsed.id.clone()) {
                                items.push(parsed);
                            }
                        }
                    }
                }
            }
        }
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(items)
    })
    .await
    .map_err(|e| format!("Failed to load saved avatars: {e}"))?
}

#[tauri::command]
fn delete_custom_avatar_preset(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let avatars_dir = state.data_dir.join("avatars");
    let meta_path = avatars_dir.join(format!("{id}.json"));
    if let Ok(raw) = std::fs::read_to_string(&meta_path) {
        if let Ok(parsed) = serde_json::from_str::<SavedCustomAvatar>(&raw) {
            let _ = std::fs::remove_file(&parsed.image_path);
        }
    }
    let _ = std::fs::remove_file(&meta_path);
    let _ = app.emit("skydesk://avatars-updated", ());
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::init();

    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("skydesk"));
            ai::providers::init_tts_disk_cache(&data_dir);
            let db_path = data_dir.join("skydesk.db");
            let storage = Storage::open(db_path).expect("Failed to initialize SQLite storage");
            let _ = storage.ensure_default_conversation();
            let settings = storage.load_settings().unwrap_or_default();
            let vault = CredentialVault::new(data_dir.clone());
            let guard = SafetyGuard::new();

            let privacy = PrivacyStatus {
                mic_active: false,
                screen_capture_active: false,
                emergency_stop_engaged: false,
                cloud_disabled: settings.privacy.disable_cloud_processing,
                assistant_paused: settings.assistant_paused,
            };

            app.manage(AppState {
                storage,
                vault,
                guard,
                confirm_hub: ConfirmationHub::new(),
                cancel_generation: Mutex::new(Arc::new(AtomicBool::new(false))),
                avatar_state: Mutex::new(if settings.assistant_paused {
                    AvatarInteractionState::Paused
                } else {
                    AvatarInteractionState::Idle
                }),
                privacy: Mutex::new(privacy),
                audio_recorder: windows_native::speech::NativeAudioRecorder::new(),
                operator_ctx: Mutex::new(OperatorContext::default()),
                data_dir,
            });

            // Restore avatar position/size and visibility
            if let Some(avatar_win) = app.get_webview_window("avatar") {
                let _ = avatar_win.set_always_on_top(settings.always_on_top);
                let size = settings.avatar.size.clamp(120, 420);
                let _ = avatar_win.set_size(PhysicalSize::new(size + 40, size + 96));
                if settings.remember_avatar_position {
                    if let (Some(x), Some(y)) = (settings.avatar.pos_x, settings.avatar.pos_y) {
                        let _ = avatar_win.set_position(PhysicalPosition::new(x, y));
                    }
                }
                if settings.launch_minimized || !settings.show_floating_avatar {
                    let _ = avatar_win.hide();
                }
            }

            // Build System Tray
            let tray_open_chat = MenuItemBuilder::with_id("tray_chat", "Open Chat").build(app)?;
            let tray_toggle_avatar =
                MenuItemBuilder::with_id("tray_avatar", "Show / Hide Avatar").build(app)?;
            let tray_settings =
                MenuItemBuilder::with_id("tray_settings", "Settings").build(app)?;
            let tray_stop =
                MenuItemBuilder::with_id("tray_stop", "Emergency Stop").build(app)?;
            let tray_exit = MenuItemBuilder::with_id("tray_exit", "Exit SKYDESK").build(app)?;
            let tray_menu = MenuBuilder::new(app)
                .items(&[
                    &tray_open_chat,
                    &tray_toggle_avatar,
                    &tray_settings,
                    &tray_stop,
                    &tray_exit,
                ])
                .build()?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("SKYDESK – AI Desktop Companion")
                .on_menu_event(|app_handle, event| match event.id().as_ref() {
                    "tray_chat" => {
                        let _ = open_or_focus_window(app_handle, "chat");
                    }
                    "tray_avatar" => {
                        if let Some(w) = app_handle.get_webview_window("avatar") {
                            if w.is_visible().unwrap_or(false) {
                                let _ = w.hide();
                            } else {
                                let _ = open_or_focus_window(app_handle, "avatar");
                            }
                        }
                    }
                    "tray_settings" => {
                        let _ = open_or_focus_window(app_handle, "settings");
                    }
                    "tray_stop" => {
                        let st = app_handle.state::<AppState>();
                        trigger_emergency_stop(app_handle.clone(), st);
                    }
                    "tray_exit" => {
                        let st = app_handle.state::<AppState>();
                        st.guard.trigger_emergency_stop();
                        app_handle.exit(0);
                    }
                    _ => {}
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            // Global menu event listener for native avatar right-click menu
            app.on_menu_event(|app_handle, event| {
                let id = event.id().as_ref().to_string();
                if matches!(
                    id.as_str(),
                    "open_chat"
                        | "start_voice"
                        | "ask_screen"
                        | "control_computer"
                        | "quick_actions"
                        | "conversation_history"
                        | "change_avatar"
                        | "voice_settings"
                        | "ai_provider_settings"
                        | "automation_permissions"
                        | "keyboard_shortcuts"
                        | "toggle_startup"
                        | "pause_assistant"
                        | "hide_avatar"
                        | "exit_app"
                ) {
                    let st = app_handle.state::<AppState>();
                    let _ = handle_menu_action(app_handle.clone(), st, id);
                }
            });

            // Intercept close on chat & settings windows so closing hides instead of destroying state
            for label in ["chat", "settings"] {
                if let Some(win) = app.get_webview_window(label) {
                    let w_clone = win.clone();
                    win.on_window_event(move |event| {
                        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                            api.prevent_close();
                            let _ = w_clone.hide();
                        }
                    });
                }
            }

            register_shortcuts(app.handle(), &settings);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            save_avatar_geometry,
            set_avatar_state,
            set_mic_active,
            get_privacy_status,
            open_window,
            hide_avatar_window,
            handle_menu_action,
            show_native_context_menu,
            list_conversations,
            create_conversation,
            get_messages,
            clear_conversation,
            delete_conversation,
            clear_all_history,
            capture_screen_context,
            stop_generation,
            trigger_emergency_stop,
            reset_emergency_stop,
            resolve_confirmation,
            get_pending_confirmation,
            send_message,
            list_quick_actions,
            save_quick_action,
            delete_quick_action,
            mark_quick_action_used,
            get_usage_summary,
            clear_response_cache,
            set_api_key,
            clear_api_key,
            get_api_key_status,
            probe_local_llm,
            list_system_voices,
            get_cursor_position,
            speak_native_tts,
            synthesize_speech_wav,
            stop_native_tts,
            start_native_mic_capture,
            stop_native_mic_capture,
            transcribe_voice_audio,
            import_custom_avatar,
            save_custom_avatar_preset,
            list_custom_avatar_presets,
            delete_custom_avatar_preset,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SKYDESK application");
}

