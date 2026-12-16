pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";
pub const DEFAULT_GEMINI_TTS_MODEL: &str = "gemini-3.8-flash-lite-tts";

pub fn resolve_gemini_tts_model() -> String {
    if let Ok(env_model) = std::env::var("SKYDESK_GEMINI_TTS_MODEL") {
        let trimmed = env_model.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    DEFAULT_GEMINI_TTS_MODEL.to_string()
}

/// Resolves the active Gemini model ID.
/// Priority: `SKYDESK_GEMINI_MODEL` env var -> non-empty configured model -> `DEFAULT_GEMINI_MODEL`.
pub fn resolve_gemini_model(configured_model: &str) -> String {
    if let Ok(env_model) = std::env::var("SKYDESK_GEMINI_MODEL") {
        let trimmed = env_model.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let trimmed_cfg = configured_model.trim();
    if trimmed_cfg.is_empty() {
        DEFAULT_GEMINI_MODEL.to_string()
    } else {
        trimmed_cfg.to_string()
    }
}

pub fn is_deprecated_gemini_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    m.starts_with("gemini-1.0")
        || m.starts_with("gemini-1.5")
        || m.starts_with("gemini-2.0")
        || m == "gemini-2.5-flash"
}

/// Uses the Gemini Developer API (`generativelanguage.googleapis.com`) as primary endpoint
/// for both `AIza*` and AI Studio `AQ.*` keys, with optional Vertex AI fallback handled by caller.
pub fn build_gemini_endpoint(model: &str, _api_key: &str, stream: bool) -> String {
    let method = if stream {
        "streamGenerateContent?alt=sse"
    } else {
        "generateContent"
    };
    format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:{method}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_and_env_override() {
        std::env::remove_var("SKYDESK_GEMINI_MODEL");
        assert_eq!(resolve_gemini_model(""), "gemini-3.5-flash-lite");
        assert_eq!(
            resolve_gemini_model("gemini-3.5-flash-lite"),
            "gemini-3.5-flash-lite"
        );

        std::env::set_var("SKYDESK_GEMINI_MODEL", "gemini-3.1-flash-lite");
        assert_eq!(
            resolve_gemini_model("gemini-3.5-flash-lite"),
            "gemini-3.1-flash-lite"
        );
        std::env::remove_var("SKYDESK_GEMINI_MODEL");
    }

    #[test]
    fn builds_endpoints_without_leaking_api_key() {
        let std_url = build_gemini_endpoint("gemini-3.5-flash-lite", "AIzaTestKey", true);
        assert_eq!(
            std_url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse"
        );
        assert!(!std_url.contains("AIzaTestKey"));

        let aq_url = build_gemini_endpoint("gemini-3.5-flash-lite", "AQ.TestToken", false);
        assert_eq!(
            aq_url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent"
        );
        assert!(!aq_url.contains("AQ.TestToken"));
    }
}
