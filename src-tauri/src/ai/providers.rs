use crate::ai::model_config::{
    build_gemini_endpoint, is_deprecated_gemini_model, resolve_gemini_model,
    resolve_gemini_tts_model, DEFAULT_GEMINI_MODEL,
};
use base64::Engine;
use crate::models::{AiProviderKind, AiSettings, ChatMessage};
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct CompletionResponse {
    pub text: String,
    pub estimated_tokens: u64,
    pub tier: String,
}

#[derive(Debug, Clone)]
pub struct PromptInput {
    pub system_prompt: String,
    pub history: Vec<ChatMessage>,
    pub user_prompt: String,
    pub screenshot_base64_jpeg: Option<String>,
}

fn estimate_tokens(input: &str, output: &str) -> u64 {
    ((input.len() + output.len()) as f64 / 4.0).ceil() as u64
}

fn build_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

fn format_reqwest_err(e: &reqwest::Error) -> String {
    use std::error::Error;
    let mut parts = vec![e.to_string()];
    let mut cur = e.source();
    while let Some(src) = cur {
        parts.push(src.to_string());
        cur = src.source();
    }
    parts.join(" -> ")
}

/// Level 2: CPU-friendly local model via Ollama or llama.cpp HTTP server.
pub async fn call_level2_local_llm(
    settings: &AiSettings,
    input: &PromptInput,
    cancel_flag: Arc<AtomicBool>,
    mut on_chunk: impl FnMut(&str),
) -> Result<CompletionResponse, String> {
    if cancel_flag.load(Ordering::SeqCst) {
        return Err("Generation cancelled".into());
    }
    let client = build_client(35)?;
    let endpoint = settings.local_endpoint.trim_end_matches('/');

    // Build compact selective history (last 6 messages max to keep CPU RAM low)
    let recent: Vec<&ChatMessage> = input
        .history
        .iter()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    if settings.local_backend == "llama_cpp" {
        let mut messages = vec![json!({ "role": "system", "content": input.system_prompt })];
        for m in recent {
            messages.push(json!({ "role": m.role, "content": m.content }));
        }
        messages.push(json!({ "role": "user", "content": input.user_prompt }));

        let resp = client
            .post(format!("{endpoint}/v1/chat/completions"))
            .json(&json!({
                "model": settings.local_model,
                "messages": messages,
                "max_tokens": settings.max_response_tokens,
                "stream": false
            }))
            .send()
            .await
            .map_err(|e| format!("Local llama.cpp request failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("llama.cpp error ({status}): {body}"));
        }
        let v: Value = resp.json().await.map_err(|e| e.to_string())?;
        let text = v["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();
        on_chunk(&text);
        let tokens = estimate_tokens(&input.user_prompt, &text);
        return Ok(CompletionResponse {
            text,
            estimated_tokens: tokens,
            tier: "level2_local_llm".into(),
        });
    }

    // Ollama streaming chat with CPU-friendly options (num_gpu: 0, configurable threads & ctx)
    let mut messages = vec![json!({ "role": "system", "content": input.system_prompt })];
    for m in recent {
        messages.push(json!({ "role": m.role, "content": m.content }));
    }
    let mut user_msg = json!({ "role": "user", "content": input.user_prompt });
    if let Some(img) = &input.screenshot_base64_jpeg {
        user_msg["images"] = json!([img]);
    }
    messages.push(user_msg);

    let num_ctx = ((settings.local_memory_limit_mb.max(512) / 512) * 1024).clamp(1024, 4096);
    let resp = client
        .post(format!("{endpoint}/api/chat"))
        .json(&json!({
            "model": settings.local_model,
            "messages": messages,
            "stream": true,
            "options": {
                "num_gpu": 0,
                "num_thread": settings.local_cpu_threads.max(1),
                "num_ctx": num_ctx,
                "num_predict": settings.max_response_tokens
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Ollama request failed ({endpoint}): {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Ollama error ({status}): {body}"));
    }

    let mut full = String::new();
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk_res) = stream.next().await {
        if cancel_flag.load(Ordering::SeqCst) {
            break;
        }
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf.drain(..=pos);
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if let Some(delta) = v["message"]["content"].as_str() {
                    full.push_str(delta);
                    on_chunk(delta);
                }
            }
        }
    }

    let tokens = estimate_tokens(&input.user_prompt, &full);
    Ok(CompletionResponse {
        text: full,
        estimated_tokens: tokens,
        tier: "level2_local_llm".into(),
    })
}

/// Level 3: Cloud AI Provider Adapters (OpenAI, Anthropic, Gemini, OpenAI-Compatible) with SSE streaming.
pub async fn call_level3_cloud(
    settings: &AiSettings,
    api_key: &str,
    input: &PromptInput,
    cancel_flag: Arc<AtomicBool>,
    on_chunk: impl FnMut(&str),
) -> Result<CompletionResponse, String> {
    call_level3_cloud_with_options(settings, api_key, input, None, false, None, cancel_flag, on_chunk)
        .await
}

/// Configurable variant supporting low-temperature structured JSON mode and higher reasoning token budgets.
pub async fn call_level3_cloud_with_options(
    settings: &AiSettings,
    api_key: &str,
    input: &PromptInput,
    temperature: Option<f32>,
    json_mode: bool,
    min_output_tokens: Option<u32>,
    cancel_flag: Arc<AtomicBool>,
    mut on_chunk: impl FnMut(&str),
) -> Result<CompletionResponse, String> {
    if api_key.trim().is_empty() {
        return Err("No API key configured for the selected cloud provider. Add your API key in Settings -> AI Provider.".into());
    }
    let client = build_client(35)?;
    let max_out_tokens = settings
        .max_response_tokens
        .max(min_output_tokens.unwrap_or(0));

    // Selective conversation history: keep last 8 turns without repeating old screenshots
    let recent: Vec<&ChatMessage> = input
        .history
        .iter()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    match settings.provider {
        AiProviderKind::Openai | AiProviderKind::OpenaiCompatible => {
            let base = if settings.base_url.trim().is_empty() {
                "https://api.openai.com/v1"
            } else {
                settings.base_url.trim_end_matches('/')
            };
            let mut messages = vec![json!({ "role": "system", "content": input.system_prompt })];
            for m in recent {
                messages.push(json!({ "role": m.role, "content": m.content }));
            }
            if let Some(img) = &input.screenshot_base64_jpeg {
                messages.push(json!({
                    "role": "user",
                    "content": [
                        { "type": "text", "text": input.user_prompt },
                        { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{img}") } }
                    ]
                }));
            } else {
                messages.push(json!({ "role": "user", "content": input.user_prompt }));
            }

            let mut req_body = json!({
                "model": settings.model,
                "messages": messages,
                "max_tokens": max_out_tokens,
                "stream": true
            });
            if let Some(temp) = temperature {
                req_body["temperature"] = json!(temp);
            }
            if json_mode {
                req_body["response_format"] = json!({ "type": "json_object" });
            }

            let resp = client
                .post(format!("{base}/chat/completions"))
                .bearer_auth(api_key)
                .json(&req_body)
                .send()
                .await
                .map_err(|e| format!("Cloud AI request failed: {e}"))?;

            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(format!("Cloud AI error ({status}): {body}"));
            }

            let mut full = String::new();
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk_res) = stream.next().await {
                if cancel_flag.load(Ordering::SeqCst) {
                    break;
                }
                let bytes = chunk_res.map_err(|e| e.to_string())?;
                buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(pos) = buf.find('\n') {
                    let line = buf[..pos].trim().to_string();
                    buf.drain(..=pos);
                    if let Some(payload) = line.strip_prefix("data:") {
                        let data = payload.trim();
                        if data == "[DONE]" {
                            continue;
                        }
                        if let Ok(v) = serde_json::from_str::<Value>(data) {
                            if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
                                full.push_str(delta);
                                on_chunk(delta);
                            }
                        }
                    }
                }
            }
            let tokens = estimate_tokens(&input.user_prompt, &full);
            Ok(CompletionResponse {
                text: full,
                estimated_tokens: tokens,
                tier: "level3_cloud".into(),
            })
        }

        AiProviderKind::Anthropic => {
            let mut messages = Vec::new();
            for m in recent {
                if m.role == "user" || m.role == "assistant" {
                    messages.push(json!({ "role": m.role, "content": m.content }));
                }
            }
            if let Some(img) = &input.screenshot_base64_jpeg {
                messages.push(json!({
                    "role": "user",
                    "content": [
                        { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": img } },
                        { "type": "text", "text": input.user_prompt }
                    ]
                }));
            } else {
                messages.push(json!({ "role": "user", "content": input.user_prompt }));
            }

            let mut req_body = json!({
                "model": settings.model,
                "max_tokens": max_out_tokens,
                "system": input.system_prompt,
                "messages": messages,
                "stream": true
            });
            if let Some(temp) = temperature {
                req_body["temperature"] = json!(temp);
            }

            let resp = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&req_body)
                .send()
                .await
                .map_err(|e| format!("Anthropic request failed: {e}"))?;

            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(format!("Anthropic error ({status}): {body}"));
            }

            let mut full = String::new();
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(chunk_res) = stream.next().await {
                if cancel_flag.load(Ordering::SeqCst) {
                    break;
                }
                let bytes = chunk_res.map_err(|e| e.to_string())?;
                buf.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(pos) = buf.find('\n') {
                    let line = buf[..pos].trim().to_string();
                    buf.drain(..=pos);
                    if let Some(payload) = line.strip_prefix("data:") {
                        if let Ok(v) = serde_json::from_str::<Value>(payload.trim()) {
                            if v["type"] == "content_block_delta" {
                                if let Some(delta) = v["delta"]["text"].as_str() {
                                    full.push_str(delta);
                                    on_chunk(delta);
                                }
                            }
                        }
                    }
                }
            }
            let tokens = estimate_tokens(&input.user_prompt, &full);
            Ok(CompletionResponse {
                text: full,
                estimated_tokens: tokens,
                tier: "level3_cloud".into(),
            })
        }

        AiProviderKind::Gemini => {
            let mut contents = Vec::new();
            for m in recent {
                let role = if m.role == "assistant" { "model" } else { "user" };
                contents.push(json!({
                    "role": role,
                    "parts": [{ "text": m.content }]
                }));
            }
            // Put visual screenshot before text instructions per Gemini multimodal best practices
            let mut parts = Vec::new();
            if let Some(img) = &input.screenshot_base64_jpeg {
                parts.push(json!({
                    "inline_data": {
                        "mime_type": "image/jpeg",
                        "data": img
                    }
                }));
            }
            parts.push(json!({ "text": input.user_prompt }));
            contents.push(json!({ "role": "user", "parts": parts }));

            let active_model = resolve_gemini_model(&settings.model);
            if is_deprecated_gemini_model(&active_model) {
                log::warn!(
                    "Configured Gemini model '{}' is deprecated; consider switching to '{}' or setting SKYDESK_GEMINI_MODEL.",
                    active_model,
                    DEFAULT_GEMINI_MODEL
                );
            }
            let stream_mode = !json_mode;
            let url = build_gemini_endpoint(&active_model, api_key, stream_mode);
            let mut gen_cfg = json!({ "maxOutputTokens": max_out_tokens });
            if let Some(temp) = temperature {
                gen_cfg["temperature"] = json!(temp);
            }
            if json_mode {
                gen_cfg["responseMimeType"] = json!("application/json");
            }
            let payload_body = json!({
                "systemInstruction": { "parts": [{ "text": input.system_prompt }] },
                "contents": contents,
                "generationConfig": gen_cfg
            });
            let mut resp = client
                .post(&url)
                .header("x-goog-api-key", api_key.trim())
                .json(&payload_body)
                .send()
                .await
                .map_err(|e| {
                    let detail = format_reqwest_err(&e);
                    log::error!("Gemini request error for '{}': {}", active_model, detail);
                    format!("Gemini request failed for model '{active_model}': {detail}")
                })?;

            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if (status.as_u16() == 401 || status.as_u16() == 403)
                    && api_key.trim().starts_with("AQ.")
                    && url.contains("generativelanguage.googleapis.com")
                {
                    let vertex_method = if stream_mode {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            let vertex_url = format!(
                "https://aiplatform.googleapis.com/v1/publishers/google/models/{active_model}:{vertex_method}"
            );
                    log::info!(
                        "Gemini Developer API rejected AQ.* key ({}); retrying model '{}' on Vertex AI endpoint",
                        status,
                        active_model
                    );
                    resp = client
                        .post(&vertex_url)
                        .header("x-goog-api-key", api_key.trim())
                        .json(&payload_body)
                        .send()
                        .await
                        .map_err(|e| {
                            let detail = format_reqwest_err(&e);
                            format!("Vertex AI fallback request failed for model '{active_model}': {detail}")
                        })?;
                    if !resp.status().is_success() {
                        let fb_status = resp.status();
                        let fb_body = resp.text().await.unwrap_or_default();
                        log::error!(
                            "Gemini API error (status={}, vertex={}, model='{}'): {}",
                            status,
                            fb_status,
                            active_model,
                            fb_body
                        );
                        return Err(format!(
                            "Gemini error ({status} on Gemini API / {fb_status} on Vertex AI) for model '{active_model}': {body}"
                        ));
                    }
                } else {
                    log::error!(
                        "Gemini API error (status={}, model='{}'): {}",
                        status,
                        active_model,
                        body
                    );
                    if status.as_u16() == 404 || body.to_lowercase().contains("not found") || body.to_lowercase().contains("not supported") {
                        return Err(format!(
                            "Configured Gemini model '{active_model}' is unavailable or unsupported ({status}). Update Model in Settings -> AI Provider (recommended: '{DEFAULT_GEMINI_MODEL}') or set SKYDESK_GEMINI_MODEL."
                        ));
                    }
                    return Err(format!("Gemini error ({status}) for model '{active_model}': {body}"));
                }
            }

            let mut full = String::new();
            if !stream_mode {
                let v: Value = resp.json().await.map_err(|e| format!("Gemini JSON decode failed: {e}"))?;
                if let Some(arr) = v["candidates"][0]["content"]["parts"].as_array() {
                    for p in arr {
                        if p["thought"].as_bool() == Some(true) {
                            continue;
                        }
                        if let Some(t) = p["text"].as_str() {
                            full.push_str(t);
                        }
                    }
                }
                if !full.is_empty() {
                    on_chunk(&full);
                }
            } else {
                let mut stream = resp.bytes_stream();
                let mut buf = String::new();
                while let Some(chunk_res) = stream.next().await {
                    if cancel_flag.load(Ordering::SeqCst) {
                        break;
                    }
                    let bytes = chunk_res.map_err(|e| e.to_string())?;
                    buf.push_str(&String::from_utf8_lossy(&bytes));
                    while let Some(pos) = buf.find('\n') {
                        let line = buf[..pos].trim().to_string();
                        buf.drain(..=pos);
                        if let Some(payload) = line.strip_prefix("data:") {
                            let data = payload.trim();
                            if data.is_empty() || data == "[DONE]" {
                                continue;
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(data) {
                                if let Some(arr) = v["candidates"][0]["content"]["parts"].as_array() {
                                    for p in arr {
                                        if p["thought"].as_bool() == Some(true) {
                                            continue;
                                        }
                                        if let Some(delta) = p["text"].as_str() {
                                            full.push_str(delta);
                                            on_chunk(delta);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !buf.trim().is_empty() {
                    if let Some(payload) = buf.trim().strip_prefix("data:") {
                        if let Ok(v) = serde_json::from_str::<Value>(payload.trim()) {
                            if let Some(arr) = v["candidates"][0]["content"]["parts"].as_array() {
                                for p in arr {
                                    if p["thought"].as_bool() == Some(true) {
                                        continue;
                                    }
                                    if let Some(delta) = p["text"].as_str() {
                                        full.push_str(delta);
                                        on_chunk(delta);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if full.trim().is_empty() {
                return Err(format!(
                    "Gemini model '{active_model}' returned an empty response. Check that '{active_model}' is supported for your API key or set SKYDESK_GEMINI_MODEL."
                ));
            }
            let tokens = estimate_tokens(&input.user_prompt, &full);
            Ok(CompletionResponse {
                text: full,
                estimated_tokens: tokens,
                tier: "level3_cloud".into(),
            })
        }
    }
}

pub async fn probe_local_models(endpoint: &str, backend: &str) -> Result<Vec<String>, String> {
    let client = build_client(5)?;
    let base = endpoint.trim_end_matches('/');
    if backend == "llama_cpp" {
        let resp = client
            .get(format!("{base}/v1/models"))
            .send()
            .await
            .map_err(|e| format!("Cannot reach llama.cpp at {base}: {e}"))?;
        let v: Value = resp.json().await.map_err(|e| e.to_string())?;
        let models = v["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["id"].as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(models);
    }

    let resp = client
        .get(format!("{base}/api/tags"))
        .send()
        .await
        .map_err(|e| format!("Cannot reach Ollama at {base}: {e}"))?;
    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let models = v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["name"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    Ok(models)
}

/// Transcribes a short recorded WAV clip (`audio_base64_wav`) using Gemini multimodal audio
/// when Gemini is configured, so voice push-to-talk works even on Linux WebKitGTK where `SpeechRecognition` is absent.
pub async fn transcribe_voice_audio(
    settings: &AiSettings,
    api_key: &str,
    audio_base64_wav: &str,
    language: &str,
) -> Result<String, String> {
    if api_key.trim().is_empty() {
        return Err("Configure a Gemini API key in Settings -> AI Provider to transcribe microphone audio on Linux.".into());
    }
    let client = build_client(25)?;
    let model = resolve_gemini_model(&settings.model);
    let url = build_gemini_endpoint(&model, api_key, false);

    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key.trim())
        .json(&json!({
            "contents": [{
                "parts": [
                    {
                        "text": format!(
                            "Transcribe the user's spoken audio verbatim in {}. Return ONLY the spoken transcript text with no quotes or extra commentary. If the audio contains only silence or noise, return an empty string.",
                            if language.is_empty() { "English" } else { language }
                        )
                    },
                    {
                        "inline_data": {
                            "mime_type": "audio/wav",
                            "data": audio_base64_wav
                        }
                    }
                ]
            }],
            "generationConfig": { "maxOutputTokens": 256, "temperature": 0.0 }
        }))
        .send()
        .await
        .map_err(|e| format!("Voice transcription failed: {}", format_reqwest_err(&e)))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Voice transcription API error ({status}): {body}"));
    }

    let v: Value = resp.json().await.map_err(|e| e.to_string())?;
    let text = v["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    Ok(text.trim().to_string())
}

fn wrap_pcm_24khz_to_wav_base64(pcm: &[u8]) -> String {
    let sample_rate: u32 = 24000;
    let byte_rate: u32 = sample_rate * 2;
    let data_len: u32 = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(pcm);
    base64::engine::general_purpose::STANDARD.encode(wav)
}

fn tts_disk_cache_dir() -> Option<&'static std::path::PathBuf> {
    TTS_DISK_DIR.get()
}

static TTS_DISK_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub fn init_tts_disk_cache(data_dir: &std::path::Path) {
    let dir = data_dir.join("tts_cache");
    let _ = std::fs::create_dir_all(&dir);
    let _ = TTS_DISK_DIR.set(dir);
}

fn tts_cache() -> &'static std::sync::Mutex<Vec<(String, String)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(String, String)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn tts_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> = std::sync::OnceLock::new();
    let res = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(18))
            .pool_max_idle_per_host(4)
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| format!("Failed to initialize persistent TTS HTTP client: {e}"))
    });
    match res {
        Ok(c) => Ok(c),
        Err(e) => Err(e.clone()),
    }
}

fn tts_model_cooldowns() -> &'static std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>> {
    static COOLDOWNS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>,
    > = std::sync::OnceLock::new();
    COOLDOWNS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Synthesizes realistic human-like neural speech as base64 WAV using Gemini TTS,
/// reusing a keep-alive HTTP pool, skipping models currently on 429/403/404 cooldown,
/// and caching repeated phrases in memory.
pub async fn synthesize_gemini_tts_wav(
    api_key: &str,
    text: &str,
    voice_persona: &str,
) -> Result<String, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("Empty text".into());
    }
    let voice_name = if voice_persona.trim().is_empty() {
        "Aoede"
    } else {
        voice_persona.trim()
    };

    let cache_key = format!("{voice_name}::{clean}");
    if let Ok(guard) = tts_cache().lock() {
        if let Some((_, wav)) = guard.iter().find(|(k, _)| k == &cache_key) {
            return Ok(wav.clone());
        }
    }

    let disk_path = tts_disk_cache_dir().map(|dir| {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(cache_key.as_bytes());
        let hex_hash = hex::encode(h.finalize());
        dir.join(format!("{hex_hash}.b64"))
    });
    if let Some(ref p) = disk_path {
        if let Ok(cached_b64) = std::fs::read_to_string(p) {
            if !cached_b64.is_empty() {
                if let Ok(mut guard) = tts_cache().lock() {
                    if guard.len() >= 40 {
                        guard.remove(0);
                    }
                    guard.push((cache_key.clone(), cached_b64.clone()));
                }
                return Ok(cached_b64);
            }
        }
    }

    let client = tts_http_client()?;
    let primary_model = resolve_gemini_tts_model();
    let defaults = [
        "gemini-3.8-flash-lite-tts",
        "gemini-3.1-flash-tts-preview",
        "gemini-2.5-flash-preview-tts",
        "gemini-3.8-flash-tts",
        "gemini-2.5-pro-preview-tts",
    ];
    let mut all_candidates = vec![primary_model];
    for m in defaults {
        if !all_candidates.iter().any(|c| c == m) {
            all_candidates.push(m.to_string());
        }
    }

    let now = std::time::Instant::now();
    let mut candidates: Vec<String> = {
        let mut active = Vec::new();
        if let Ok(cd) = tts_model_cooldowns().lock() {
            for m in &all_candidates {
                if let Some(until) = cd.get(m) {
                    if *until > now {
                        continue;
                    }
                }
                active.push(m.clone());
            }
        }
        if active.is_empty() {
            all_candidates
        } else {
            active
        }
    };

    // Put fallback safety backstop list in case every cooled-down one wasn't enough
    let mut last_err = String::new();
    let total = candidates.len();
    for (idx, tts_model) in candidates.drain(..).enumerate() {
        let url = build_gemini_endpoint(&tts_model, api_key, false);
        let mut resp = client
            .post(&url)
            .header("x-goog-api-key", api_key.trim())
            .json(&json!({
                "contents": [{ "parts": [{ "text": clean }] }],
                "generationConfig": {
                    "responseModalities": ["AUDIO"],
                    "speechConfig": {
                        "voiceConfig": {
                            "prebuiltVoiceConfig": { "voiceName": voice_name }
                        }
                    }
                }
            }))
            .send()
            .await
            .map_err(|e| format!("Gemini TTS request failed: {}", format_reqwest_err(&e)))?;

        if resp.status().as_u16() == 400 {
            let err_body = resp.text().await.unwrap_or_default();
            if err_body.contains("only be used for TTS") {
                resp = client
                    .post(&url)
                    .header("x-goog-api-key", api_key.trim())
                    .json(&json!({
                        "contents": [{ "parts": [{ "text": format!("Read the following transcript aloud verbatim:\n{clean}") }] }],
                        "generationConfig": {
                            "responseModalities": ["AUDIO"],
                            "speechConfig": {
                                "voiceConfig": {
                                    "prebuiltVoiceConfig": { "voiceName": voice_name }
                                }
                            }
                        }
                    }))
                    .send()
                    .await
                    .map_err(|e| format!("Gemini TTS request failed: {}", format_reqwest_err(&e)))?;
            } else {
                last_err = format!("Gemini TTS error (400 Bad Request) on {tts_model}: {err_body}");
                if idx + 1 < total {
                    continue;
                }
                return Err(last_err);
            }
        }

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            last_err = format!("Gemini TTS error ({status}) on {tts_model}: {body}");
            let code = status.as_u16();
            if code == 400 || code == 429 || code == 403 || code == 404 {
                if code != 400 {
                    let is_per_minute = code == 429
                        && body.contains("PerMinute")
                        && !body.contains("PerDay")
                        && !body.contains("limit: 0");
                    let cooldown_secs = if is_per_minute { 15 } else { 300 };
                    if let Ok(mut cd) = tts_model_cooldowns().lock() {
                        cd.insert(
                            tts_model.clone(),
                            std::time::Instant::now()
                                + std::time::Duration::from_secs(cooldown_secs),
                        );
                    }
                }
                if idx + 1 < total {
                    log::warn!("TTS model '{tts_model}' returned {status}; trying next Gemini TTS model");
                    continue;
                }
            }
            return Err(last_err);
        }

        let v: Value = resp.json().await.map_err(|e| e.to_string())?;
        let inline = &v["candidates"][0]["content"]["parts"][0]["inlineData"];
        let b64 = inline["data"]
            .as_str()
            .ok_or_else(|| "Gemini TTS returned no inlineData audio".to_string())?;
        let mime = inline["mimeType"].as_str().unwrap_or("audio/wav").to_lowercase();

        let wav_b64 = if mime.contains("wav") {
            b64.to_string()
        } else {
            let pcm = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|e| format!("Invalid PCM base64: {e}"))?;
            wrap_pcm_24khz_to_wav_base64(&pcm)
        };

        if let Some(ref p) = disk_path {
            let _ = std::fs::write(p, &wav_b64);
        }
        if let Ok(mut guard) = tts_cache().lock() {
            if guard.len() >= 40 {
                guard.remove(0);
            }
            guard.push((cache_key, wav_b64.clone()));
        }
        return Ok(wav_b64);
    }

    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::credentials::CredentialVault;

    #[tokio::test]
    async fn live_gemini_stream_works_when_key_configured() {
        let home = std::env::var("HOME").unwrap_or_default();
        let data_dir = std::path::PathBuf::from(home).join(".local/share/com.skydesk.companion");
        let vault = CredentialVault::new(data_dir);
        let Ok(Some(api_key)) = vault.get_key(&AiProviderKind::Gemini) else {
            return;
        };

        let mut settings = AiSettings::default();
        settings.provider = AiProviderKind::Gemini;
        settings.model = "gemini-3.5-flash-lite".into();
        settings.max_response_tokens = 64;

        let input = PromptInput {
            system_prompt: "Reply concisely.".into(),
            history: vec![],
            user_prompt: "Say hello in 3 words.".into(),
            screenshot_base64_jpeg: None,
        };
        let mut chunks = Vec::new();
        let resp = call_level3_cloud(
            &settings,
            &api_key,
            &input,
            Arc::new(AtomicBool::new(false)),
            |c| chunks.push(c.to_string()),
        )
        .await
        .expect("Gemini 3.5 Flash-Lite call should succeed");

        assert!(!resp.text.trim().is_empty());
        assert_eq!(resp.tier, "level3_cloud");
        assert!(!chunks.is_empty());
    }

    #[tokio::test]
    async fn live_gemini_tts_fallback_works_when_key_configured() {
        let home = std::env::var("HOME").unwrap_or_default();
        let data_dir = std::path::PathBuf::from(home).join(".local/share/com.skydesk.companion");
        let vault = CredentialVault::new(data_dir);
        let Ok(Some(api_key)) = vault.get_key(&AiProviderKind::Gemini) else {
            return;
        };

        let b64 = match synthesize_gemini_tts_wav(&api_key, "Hello!", "Aoede").await {
            Ok(v) => v,
            Err(e) if e.contains("429") || e.contains("RESOURCE_EXHAUSTED") => return,
            Err(e) => panic!("Gemini neural TTS failed with non-quota error: {e}"),
        };
        let wav = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("valid base64 wav");
        assert!(wav.len() > 100);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }

    #[test]
    fn wraps_pcm_24khz_to_valid_wav_header() {
        let pcm = vec![0u8; 480];
        let b64 = wrap_pcm_24khz_to_wav_base64(&pcm);
        let wav = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        assert_eq!(wav.len(), 44 + 480);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }
}

