# SKYDESK – AI Desktop Companion for Windows

SKYDESK is a lightweight, Windows-native AI desktop companion built with **Tauri 2**, **Rust**, **React**, **TypeScript**, and **Tailwind CSS**. It combines a transparent floating 2D animated avatar, push-to-talk voice assistant, compact chat window, on-demand screen awareness, and an **Observe → Understand → Plan → Act → Verify** Windows computer-use engine.

## Key Features

- **Transparent Always-On-Top Floating 2D Avatar**: Lightweight SVG/custom PNG/GIF character with `idle`, `listening`, `thinking`, `speaking` (audio-amplitude mouth sync), `error`, and `paused` states, subtle speech bubble, listening & screen-capture indicators, multi-monitor drag/position persistence, and corner resize.
- **Native 15-Item Right-Click Context Menu + System Tray**: Quick access to Chat, Voice, Screen Understanding, Computer Control, Quick Actions, History, Avatar customization, Settings, Startup toggle, Pause, Hide, and Exit.
- **Compact Chat Interface**: Light & Dark themes, conversation history, timestamps, streaming responses, Stop Generation, Copy Response, Clear Conversation, and shared chat + voice conversation memory.
- **Resource-Efficient Voice Assistant**: Push-to-talk default (plus optional continuous mode), microphone RMS amplitude mouth sync, voice interruption, offline Windows SAPI speech synthesis, and configurable mic/speaker/voice/rate.
- **On-Demand Desktop Understanding**: Captures the screen only when requested (`Ask Screen` or active computer-use step), paired with Windows UI Automation (`IUIAutomation`) window and control inspection.
- **Safe Windows Computer Control**: Uses Windows UI Automation first, `SendInput` API for mouse/keyboard/drag/scroll/shortcuts, optional Playwright browser automation (`scripts/playwright-runner.mjs`), app allowlists/blocklists, sensitive action confirmation dialogs, and an instant Emergency Stop shortcut (`Ctrl+Shift+Escape`).
- **3-Level Hybrid AI Router**:
  - **Level 1**: Local deterministic command execution (0 AI tokens).
  - **Level 2**: Optional CPU-friendly Ollama / `llama.cpp` local models.
  - **Level 3**: Cloud AI adapters (OpenAI, Anthropic, Gemini, OpenAI-compatible) with selective history, SHA-256 response caching, daily token caps, and a live Usage Dashboard.
- **Security & Privacy**: API keys stored via Windows Credential Manager + DPAPI (`CryptProtectData`), local SQLite persistence, no continuous screen recording or background audio capture.

## Folder Structure

```text
├── src/                          # React + TypeScript frontend
│   ├── components/
│   │   ├── AvatarSvg.tsx         # 2D animated companion & custom PNG/GIF renderer
│   │   ├── AvatarWindow.tsx      # Transparent draggable/resizable floating window & menu
│   │   ├── ChatWindow.tsx        # Compact chat, history, quick actions, voice & control UI
│   │   └── SettingsWindow.tsx    # 7-tab settings, usage dashboard & privacy controls
│   ├── services/
│   │   ├── tauriBridge.ts        # Typed Tauri IPC & event subscriptions
│   │   └── voiceService.ts       # Push-to-talk STT, WebAudio RMS amplitude, TTS
│   ├── styles/index.css          # Theme tokens (light-dark + prefers-color-scheme)
│   ├── types/skydesk.ts          # Shared TypeScript interfaces
│   ├── App.tsx
│   └── main.tsx
├── src-tauri/                    # Rust + Windows native backend
│   ├── capabilities/default.json
│   ├── icons/
│   ├── src/
│   │   ├── ai/                   # Level 1 local engine, Level 2/3 adapters, hybrid router
│   │   ├── computer_use/         # Observe->Understand->Plan->Act->Verify + Playwright bridge
│   │   ├── security/             # Windows Credential Manager/DPAPI & SafetyGuard
│   │   ├── storage/              # Bundled SQLite persistence & SHA-256 response cache
│   │   ├── windows_native/       # SendInput, IUIAutomation, on-demand capture, SAPI TTS
│   │   ├── lib.rs                # Tauri commands, tray, shortcuts, window orchestration
│   │   ├── main.rs
│   │   └── models.rs
│   ├── Cargo.toml
│   └── tauri.conf.json           # Multi-window config + Windows NSIS (.exe) & MSI bundle
├── scripts/
│   └── playwright-runner.mjs     # Optional Playwright browser automation sidecar
├── docs/
│   └── API_PROVIDERS.md          # Provider & offline/online feature documentation
└── .env.example
```

## Setup & Development

### Prerequisites (Windows 10 / Windows 11)
- **Node.js 20+** and **npm**
- **Rust toolchain** (`rustup` stable MSVC: `x86_64-pc-windows-msvc`)
- **Microsoft Edge WebView2 Runtime** (pre-installed on Windows 11 and modern Windows 10)
- **Visual Studio Build Tools** (Desktop development with C++) for compiling Rust + Windows installers (NSIS / WiX)
- *(Optional)* **Playwright** (`npm install -D playwright`) if you want structured browser automation via `scripts/playwright-runner.mjs`

### Install & Run in Development

```bash
npm install
npm run tauri dev
```

### Build Windows Production Installers (`.exe` & `.msi`)

Run on Windows:

```bash
npm run build
npm run tauri build
```

Tauri outputs the Windows installers under:
- `src-tauri/target/release/bundle/nsis/SKYDESK_1.0.0_x64-setup.exe`
- `src-tauri/target/release/bundle/msi/SKYDESK_1.0.0_x64_en-US.msi`

## Default Global Shortcuts

- `Ctrl+Shift+Space`: Toggle Chat Window
- `Ctrl+Shift+V`: Voice Push-to-Talk
- `Ctrl+Shift+S`: Ask About Current Screen
- `Ctrl+Shift+A`: Show / Hide Floating Avatar
- `Ctrl+Shift+Escape`: **Emergency Stop** (immediately cancels automation & generation)

All shortcuts can be customized in `Settings -> Shortcuts`.

## Additional Documentation

- [API Provider & Offline Guide](docs/API_PROVIDERS.md)
- [Sample Environment Config](.env.example)

