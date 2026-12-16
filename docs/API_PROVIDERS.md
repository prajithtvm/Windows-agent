# SKYDESK AI Provider & Offline Architecture Guide

SKYDESK uses a **3-Level Hybrid AI Architecture** to minimize token costs, preserve privacy, and run smoothly on Windows 10/11 PCs with 8 GB RAM and no dedicated GPU.

## Level 1 — Local Execution (Default, Zero Tokens, Offline)

Simple desktop commands execute immediately via Rust + Windows APIs without contacting any AI model:

- `open chrome`, `open vs code`, `open file explorer`, `open calculator`, `open notepad`
- `close chrome` / `switch to <window title>`
- `mute volume`, `volume up`, `volume down`
- `take screenshot`
- `lock windows`
- `open website https://react.dev`
- `press ctrl+c` / `shortcut alt+tab`
- `search files <query>`
- `open settings`, `open chat history`, `start new chat`, `pause assistant`, `hide avatar`

## Level 2 — Lightweight Local Intelligence (Optional, CPU-Compatible, Offline)

When you enable **Local Model** in `Settings -> AI Provider`:

### Option A: Ollama (Recommended for CPU)
1. Install Ollama for Windows from https://ollama.com
2. Pull a small quantized CPU-friendly model (fits comfortably in 8 GB RAM):
   ```powershell
   ollama pull qwen2.5:3b
   ```
3. In SKYDESK `Settings -> AI Provider`:
   - Enable **Level 2 · Lightweight Local Model**
   - Runtime: `Ollama (CPU quantized)`
   - Endpoint: `http://127.0.0.1:11434`
   - Model: `qwen2.5:3b`
   - CPU Threads: `4` (adjust for your CPU)
   - RAM Cap: `2048 MB`
   - Click **Test Local Model Connection**

SKYDESK passes `num_gpu: 0` so inference runs cleanly on CPU without requiring a dedicated GPU.

### Option B: llama.cpp Server
Start `llama-server` with an OpenAI-compatible port and select `llama.cpp server` in Settings:
```powershell
llama-server.exe -m path\to\model.gguf --port 8080 -t 4 -c 2048
```

## Level 3 — Cloud AI Reasoning (On-Demand Only)

Cloud providers are used only when needed: complex reasoning, summarizing long content, analyzing on-demand screenshots, or multi-step computer-use planning.

Supported providers:
1. **OpenAI**: `gpt-4o-mini` (fast/low-cost), `gpt-4o` (vision + complex reasoning)
2. **Anthropic**: `claude-3-5-haiku-latest`, `claude-3-5-sonnet-latest`
3. **Google Gemini**: `gemini-3.5-flash-lite` (default fast GA Flash model; configurable via `SKYDESK_GEMINI_MODEL` / `VITE_GEMINI_MODEL`), `gemini-3.1-flash-lite`, `gemini-3-flash-preview`, `gemini-3.8-flash`
4. **OpenAI-Compatible**: Groq, Together, OpenRouter, Azure OpenAI, or self-hosted gateways via custom Base URL

### Secure Credential Storage
API keys entered in `Settings -> AI Provider` are stored via:
- **Windows**: `CredWriteW` / `CredReadW` in **Windows Credential Manager**, encrypted with **DPAPI (`CryptProtectData`)**.
- Keys are never written to plaintext JSON or SQLite settings tables.

## Features Requiring Internet Access vs. Offline

| Feature | Offline? | Notes |
| --- | --- | --- |
| Floating 2D avatar, drag/resize, tray, shortcuts | Yes | 100% local |
| Level 1 app/window/volume/lock/file commands | Yes | Uses Win32 & UI Automation |
| Windows offline TTS (`System.Speech`) | Yes | Uses installed Windows SAPI voices |
| Local SQLite chat history & Quick Actions | Yes | Stored in `%APPDATA%\com.skydesk.companion\skydesk.db` |
| Level 2 local LLM (Ollama / llama.cpp) | Yes | Runs locally on CPU |
| Level 3 Cloud AI (OpenAI / Anthropic / Gemini) | No | Requires HTTPS & user API key |
| Browser web summarization (Playwright) | No | Requires internet for target websites |

