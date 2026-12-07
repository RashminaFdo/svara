<p align="center">
  <img src="assets/logo.png" alt="Svara Logo" width="128" height="128" />
</p>

<h1 align="center">Svara (ස්වර)</h1>

<p align="center">
  <strong>Ultra-lightweight Windows Push-to-Talk Voice-to-Text for Sinhala &amp; English</strong><br/>
  Built in pure Rust + native Win32 API — kilobytes of background RAM, zero Electron, zero bloat.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6?style=flat-square&logo=windows" alt="Windows" />
  <img src="https://img.shields.io/badge/Built%20With-Rust-DEA584?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Languages-Sinhala%20%2B%20English-22D3EE?style=flat-square" alt="Languages" />
  <img src="https://img.shields.io/badge/License-MIT-10B981?style=flat-square" alt="MIT License" />
</p>

---

## Why Svara?

Typing in **Sinhala (සිංහල)**, **English**, or mixing both (**Singlish / code-switching**) while coding in heavy IDEs like **Android Studio**, VS Code, or chatting shouldn't require a 300 MB Electron app eating your RAM.

**Svara** lives quietly in your Windows system tray:
1. **Hold** your Push-to-Talk hotkey (default: **`Right Alt`**) anywhere you're typing.
2. **Speak** in Sinhala, English, or a mix of both.
3. **Release** the hotkey — Svara transcribes your speech in milliseconds and **pastes it right at your cursor** without stealing window focus.

---

## Features

- **Ultra-Low Resource Footprint** — Written in pure Rust + native Win32 (`windows-sys`, `winmm`, GDI, Schannel). Zero async runtime threads when idle, zero WebView2/Electron, and automatic working-set trimming so it stays tiny in the background alongside Android Studio or Docker.
- **Sinhala, English & Auto Code-Switching** — Instantly switch between `Auto (SI+EN)`, `සිංහල (Sinhala)`, and `English` directly from the system tray menu.
- **100% Free Install-and-Play (No API Key Needed by Default!)**:
  - **Built-in Free Offline AI (Default)** — Zero API keys, zero accounts, works completely offline for Sinhala & English! Automatically downloads the open-source Whisper AI once on first use, runs **on-demand at low priority (`BELOW_NORMAL`) with capped threads**, and exits immediately after pasting so **0 MB of AI RAM** stays in memory when idle alongside Android Studio.
  - **Optional Free Cloud Engines (with built-in step-by-step links & guides in Settings)**:
    - **Groq Whisper (`whisper-large-v3-turbo`)** — Free tier (no credit card), ~200ms ultra-fast speed.
    - **Google Gemini (`gemini-2.5-flash`)** — Free tier via Google AI Studio, industry-leading Sinhala & Singlish code-switching accuracy.
    - **Custom OpenAI-Compatible Endpoint** — Point Svara to any local or custom server.
- **macOS Liquid Glass UI Everywhere** — Both the **Settings window** and the **floating AI voice pill** use real-time Windows DWM Acrylic frosted glass that dynamically blurs and refracts whatever app or wallpaper is behind them, complete with specular glass highlights and luminous rims.
- **60fps Audio-Reactive AI Voice Orb & Liquid Waveform** — Appears only when you hold your hotkey. Features a Grok/Siri-inspired glowing plasma orb and 9-bar vocal-formant liquid waveform that expands, blooms, and surges in real time with your voice pitch and loudness — completely click-through and focus-safe.
- **Subtle Synthesized Audio Chimes** — Soft start/stop tones generated in-memory (no external audio files).
- **Smart Clipboard Handling** — Pastes full Unicode (including Sinhala script) reliably into any app (Android Studio, Chrome, Notepad, Word, Slack, WhatsApp, terminals) and restores your previous clipboard contents automatically.
- **Recent Transcription History** — Access your last 10 dictations right from the tray menu and click any item to copy it again.
- **Customizable Hotkeys & Auto-Start** — Choose between `Right Alt`, `Right Ctrl`, `Ctrl + Space`, `Alt + Space`, `F9`, or `Caps Lock (Hold)`, plus one-click Start with Windows.

---

## Installation

### Option 1: Windows Installer (Recommended)
1. Download **`Svara-Setup-1.2.0.exe`** from the [Releases](https://github.com/RashminaFdo/svara/releases) page.
2. Run the installer (no administrator privileges required).
3. Launch **Svara** — it appears in your system tray!

### Option 2: Portable EXE
1. Download **`svara.exe`** from the [Releases](https://github.com/RashminaFdo/svara/releases) page.
2. Run it directly from anywhere — no installation needed.

---

## Quick Setup (Free API Key — 30 Seconds)

On first launch, Svara opens its **Settings** window:

- **For Ultra-Fast Free Transcription (Groq)**:
  1. Click **`Get Free Groq Key ↗`** (opens [console.groq.com/keys](https://console.groq.com/keys) — free, no credit card).
  2. Create a key, paste it into Svara, and click **Save Settings**.
- **For Best Sinhala & Singlish Code-Switching Accuracy (Google Gemini)**:
  1. Select **Google Gemini (Free & Best Sinhala)** as the Speech Engine.
  2. Click **`Get Free Gemini Key ↗`** (opens [aistudio.google.com/apikey](https://aistudio.google.com/apikey) — free).
  3. Paste the key and click **Save Settings**.

Then simply click into any text box, **hold `Right Alt`**, speak, and **release**!

---

## Building from Source

### Prerequisites
- [Rust](https://rustup.rs/) (MSVC toolchain on Windows)
- Optional: [Inno Setup 6](https://jrsoftware.org/isinfo.php) (to build the Windows installer)

### Build Commands
```powershell
# Build size- & speed-optimized standalone executable
cargo build --release
# Output: target\release\svara.exe

# Build Windows Setup installer (optional)
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\svara.iss
# Output: dist\Svara-Setup-1.0.0.exe
```

---

## Architecture

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Single-instance guard, Win32 message loop, orchestration |
| `src/hotkey.rs` | Global `WH_KEYBOARD_LL` push-to-talk hook (zero key-repeat, focus-safe) |
| `src/audio.rs` | On-demand Win32 `waveIn` 16kHz mono PCM capture + WAV encoder + chime synth |
| `src/stt.rs` | Lightweight synchronous HTTP client (`ureq` + Windows Schannel TLS) for Groq, Gemini & custom endpoints |
| `src/paste.rs` | Unicode clipboard paste (`SendInput` `Ctrl+V`) with automatic clipboard restore |
| `src/overlay.rs` | Pure Win32 GDI translucent rounded pill indicator (`WS_EX_NOACTIVATE`) |
| `src/tray.rs` | Native `Shell_NotifyIconW` tray icon & dynamic menu (languages, engines, history) |
| `src/settings_ui.rs` | Pure Win32 native Settings dialog (destroyed on close to free memory) |
| `src/autostart.rs` | `HKCU\...\Run` Windows startup registry integration |
| `src/memory.rs` | `K32EmptyWorkingSet` idle memory trimming |

---

## License

MIT License — see [LICENSE](LICENSE) for details.
