use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AvatarInteractionState {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Error,
    Paused,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    Openai,
    Anthropic,
    Gemini,
    OpenaiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionPreference {
    HybridCostSaver,
    PreferLocal,
    CloudPriority,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutSettings {
    pub toggle_chat: String,
    pub push_to_talk: String,
    pub ask_screen: String,
    pub emergency_stop: String,
    pub toggle_avatar: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            toggle_chat: "Ctrl+Shift+Space".into(),
            push_to_talk: "Ctrl+Shift+V".into(),
            ask_screen: "Ctrl+Shift+S".into(),
            emergency_stop: "Ctrl+Shift+Escape".into(),
            toggle_avatar: "Ctrl+Shift+A".into(),
        }
    }
}

fn default_one() -> f32 {
    1.0
}

fn default_fit_mode() -> String {
    "contain".into()
}

fn default_frame_mode() -> String {
    "free".into()
}

fn default_face_color() -> String {
    "#0f172a".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomImageTransform {
    #[serde(default)]
    pub offset_x: f32,
    #[serde(default)]
    pub offset_y: f32,
    #[serde(default = "default_one")]
    pub scale: f32,
    #[serde(default)]
    pub rotate: f32,
    #[serde(default = "default_fit_mode")]
    pub fit_mode: String,
    #[serde(default = "default_frame_mode")]
    pub frame_mode: String,
}

impl Default for CustomImageTransform {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            rotate: 0.0,
            fit_mode: default_fit_mode(),
            frame_mode: default_frame_mode(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceOverlayTransform {
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub offset_x: f32,
    #[serde(default)]
    pub offset_y: f32,
    #[serde(default = "default_one")]
    pub scale: f32,
    #[serde(default = "default_one")]
    pub scale_x: f32,
    #[serde(default = "default_one")]
    pub scale_y: f32,
    #[serde(default)]
    pub rotate: f32,
    #[serde(default = "default_face_color")]
    pub feature_color: String,
    #[serde(default)]
    pub show_cheeks: bool,
}

impl Default for FaceOverlayTransform {
    fn default() -> Self {
        Self {
            visible: true,
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotate: 0.0,
            feature_color: default_face_color(),
            show_cheeks: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCustomAvatar {
    pub id: String,
    pub name: String,
    pub image_path: String,
    pub image_data_url: String,
    pub custom_image_transform: CustomImageTransform,
    pub face_overlay_transform: FaceOverlayTransform,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarSettings {
    pub preset: String,
    pub size: u32,
    pub animation_speed: f32,
    pub show_speech_bubble: bool,
    pub idle_animation: bool,
    pub custom_avatar_path: Option<String>,
    #[serde(default)]
    pub custom_image_transform: CustomImageTransform,
    #[serde(default)]
    pub face_overlay_transform: FaceOverlayTransform,
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
}

impl Default for AvatarSettings {
    fn default() -> Self {
        Self {
            preset: "orbital".into(),
            size: 200,
            animation_speed: 1.0,
            show_speech_bubble: true,
            idle_animation: true,
            custom_avatar_path: None,
            custom_image_transform: CustomImageTransform::default(),
            face_overlay_transform: FaceOverlayTransform::default(),
            pos_x: None,
            pos_y: None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

fn default_neural_voice() -> String {
    "Aoede".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSettings {
    pub microphone_id: String,
    pub speaker_id: String,
    pub voice_name: String,
    pub language: String,
    pub speech_rate: f32,
    pub push_to_talk: bool,
    pub continuous_listening: bool,
    pub prefer_windows_tts: bool,
    pub prefer_windows_stt: bool,
    pub cloud_tts_enabled: bool,
    #[serde(default = "default_true")]
    pub prefer_neural_tts: bool,
    #[serde(default = "default_neural_voice")]
    pub neural_voice_name: String,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            microphone_id: "default".into(),
            speaker_id: "default".into(),
            voice_name: "default".into(),
            language: "en-US".into(),
            speech_rate: 1.0,
            push_to_talk: true,
            continuous_listening: false,
            prefer_windows_tts: true,
            prefer_windows_stt: true,
            cloud_tts_enabled: true,
            prefer_neural_tts: true,
            neural_voice_name: "Aoede".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    pub provider: AiProviderKind,
    pub model: String,
    pub base_url: String,
    pub local_enabled: bool,
    pub local_backend: String, // "ollama" | "llama_cpp"
    pub local_endpoint: String,
    pub local_model: String,
    pub local_cpu_threads: u32,
    pub local_memory_limit_mb: u32,
    pub daily_token_limit: u64,
    pub max_response_tokens: u32,
    pub execution_preference: ExecutionPreference,
    pub cache_enabled: bool,
    pub cache_ttl_seconds: u64,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: AiProviderKind::Gemini,
            model: crate::ai::model_config::DEFAULT_GEMINI_MODEL.into(),
            base_url: String::new(),
            local_enabled: false,
            local_backend: "ollama".into(),
            local_endpoint: "http://127.0.0.1:11434".into(),
            local_model: "qwen2.5:3b".into(),
            local_cpu_threads: 4,
            local_memory_limit_mb: 2048,
            daily_token_limit: 200_000,
            max_response_tokens: 1024,
            execution_preference: ExecutionPreference::HybridCostSaver,
            cache_enabled: true,
            cache_ttl_seconds: 3600,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlSettings {
    pub allow_mouse: bool,
    pub allow_keyboard: bool,
    pub allow_screenshot: bool,
    pub confirm_sensitive_actions: bool,
    pub allowed_apps: Vec<String>,
    pub blocked_apps: Vec<String>,
    pub max_automation_steps: u32,
    pub use_playwright_for_browser: bool,
    #[serde(default = "default_true")]
    pub background_mode: bool,
    #[serde(default = "default_false")]
    pub private_capture_mode: bool,
    #[serde(default)]
    pub private_capture_apps: Vec<String>,
    #[serde(default = "default_false")]
    pub dry_run_mode: bool,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            allow_mouse: true,
            allow_keyboard: true,
            allow_screenshot: true,
            confirm_sensitive_actions: true,
            allowed_apps: vec![
                "chrome".into(),
                "msedge".into(),
                "firefox".into(),
                "code".into(),
                "figma".into(),
                "terminal".into(),
                "explorer".into(),
                "notepad".into(),
                "calc".into(),
                "gnome-text-editor".into(),
                "nautilus".into(),
            ],
            blocked_apps: vec![
                "regedit".into(),
                "powershell".into(),
                "cmd".into(),
                "diskpart".into(),
            ],
            max_automation_steps: 12,
            use_playwright_for_browser: true,
            background_mode: true,
            private_capture_mode: false,
            private_capture_apps: vec![],
            dry_run_mode: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacySettings {
    pub store_conversations_locally: bool,
    pub disable_cloud_processing: bool,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            store_conversations_locally: true,
            disable_cloud_processing: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub start_with_windows: bool,
    pub launch_minimized: bool,
    pub show_floating_avatar: bool,
    pub always_on_top: bool,
    pub remember_avatar_position: bool,
    pub language: String,
    pub theme: String, // "system" | "light" | "dark"
    pub lightweight_mode: bool,
    pub assistant_paused: bool,
    pub avatar: AvatarSettings,
    pub voice: VoiceSettings,
    pub ai: AiSettings,
    pub control: ControlSettings,
    pub privacy: PrivacySettings,
    pub shortcuts: ShortcutSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            launch_minimized: false,
            show_floating_avatar: true,
            always_on_top: true,
            remember_avatar_position: true,
            language: "en-US".into(),
            theme: "system".into(),
            lightweight_mode: false,
            assistant_paused: false,
            avatar: AvatarSettings::default(),
            voice: VoiceSettings::default(),
            ai: AiSettings::default(),
            control: ControlSettings::default(),
            privacy: PrivacySettings::default(),
            shortcuts: ShortcutSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub conversation_id: String,
    pub role: String, // "user" | "assistant" | "system"
    pub content: String,
    pub timestamp: String,
    pub source_mode: String, // "chat" | "voice" | "screen" | "automation"
    pub execution_tier: Option<String>, // "level1_local" | "level2_local_llm" | "level3_cloud" | "cached"
    pub tokens_used: u64,
    pub has_screenshot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAction {
    pub id: String,
    pub name: String,
    pub description: String,
    pub command_prompt: String,
    pub action_type: String, // "local" | "natural_language"
    pub icon: String,
    pub pinned: bool,
    pub usage_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub total_requests: u64,
    pub level1_local_requests: u64,
    pub level2_local_llm_requests: u64,
    pub level3_cloud_requests: u64,
    pub cached_requests: u64,
    pub estimated_tokens_today: u64,
    pub estimated_tokens_total: u64,
    pub daily_token_limit: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiElementInfo {
    pub name: String,
    pub control_type: String,
    pub automation_id: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub title: String,
    pub process_name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_foreground: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenContext {
    pub captured_at: String,
    pub width: u32,
    pub height: u32,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub image_width: u32,
    pub image_height: u32,
    pub active_window: Option<WindowInfo>,
    pub visible_windows: Vec<WindowInfo>,
    pub ui_elements: Vec<UiElementInfo>,
    pub image_base64_jpeg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseStepEvent {
    pub task_id: String,
    pub step_index: u32,
    pub phase: String, // "observe" | "understand" | "plan" | "act" | "verify" | "awaiting_confirmation" | "completed" | "stopped" | "error"
    pub summary: String,
    pub detail: Option<String>,
    pub requires_confirmation: bool,
    pub confirmation_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyStatus {
    pub mic_active: bool,
    pub screen_capture_active: bool,
    pub emergency_stop_engaged: bool,
    pub cloud_disabled: bool,
    pub assistant_paused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyStatus {
    pub provider: AiProviderKind,
    pub configured: bool,
    pub masked_preview: Option<String>,
    pub storage_backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReplyPayload {
    pub conversation_id: String,
    pub user_message: ChatMessage,
    pub assistant_message: ChatMessage,
    pub spoken_summary: String,
    pub execution_tier: String,
}

