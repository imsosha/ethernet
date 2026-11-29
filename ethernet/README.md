<p align="center">
  <img src="docs/ethernet-logo.gif" width="560" alt="Ethernet" />
</p>

<h1 align="center">Ethernet Telegram Client</h1>

<p align="center">
  <b>Fast, aesthetic, privacy-first Telegram desktop client built on Tauri 2.0, Rust, and Web Z.</b>
</p>

<p align="center">
  <b>English</b> |
  <a href="README.ru.md">Русский</a>
</p>

---

## :: Overview

**Ethernet** is a lightweight desktop Telegram client combining a native **Tauri 2.0 (Rust + WebView2 / WebKitGTK)** backend with a heavily customized **Web Z** interface. It includes offline AI translation and voice transcription, a native proxy and MTProto bridge, privacy/ghost tools, a live theme engine, and a sandboxed plugin system.

---

## :: Key Features

### [+] Native Tauri 2.0 Core & Performance
- **Rust Native Backend**: Direct native modules for settings encryption, custom `app://` protocol serving, tray/notifications, media controls (SMTC), and network relays.
- **Memory Optimization**: Automatic host and WebView2 child-process working-set trimming, bounded disk/media caches, and instant single-instance window focusing.
- **Native Desktop Integration**: Frameless custom titlebar, persisted window geometry & UI zoom, native Windows Toast notifications with contact avatars, and tray popup controls.

### [+] Offline AI Translator (No Premium Required)
- **Bergamot WASM Engine**: Downloads language pairs on demand directly from Mozilla's model catalog, runs in a Web Worker, and auto-unloads after idle time (`0 MB` idle footprint).
- **WebView2 AI & Fallback**: Supports native `window.Translator` alongside Telegram API fallback.
- **Format-Safe Translation**: Preserves `@mentions`, `#hashtags`, links, code blocks, and emojis intact, with single-message and full-chat translation.

### [+] Offline Voice & Video Note Transcription
- **Local Whisper ONNX**: Transcribes voice messages and round video notes completely on-device (`Tiny`, `Base`, or `Small` models) without Telegram Premium or cloud uploads.
- **Auto Language Detection**: Automatic speech language detection or manual language override with idle memory unloading.

### [+] Built-in Network, Proxy & Bypass Engine
- **Hot-Swappable Proxy Relay**: Native Rust `SOCKS5` / `SOCKS4` / `HTTP` / `HTTPS` relay for WebView2 traffic with live switching (no restart needed).
- **MTProto & WebProxy Bridge**: Built-in support for `plain`, `dd` (padded intermediate), and `ee` (FakeTLS) MTProto secrets plus `tg://socks?` and `tg://proxy?` one-click link import.
- **TG WebSocket Bypass & Diagnostics**: Edge IP selection, latency ping checks, and real-time geo/route status card.

### [+] Privacy & Ghost Essentials
- **Privacy Mode (`Alt+P`)**: Hide sensitive UI elements on screen using `Blur` or animated `Ransom` scrambling with hover-to-reveal across 8 targets (avatars, chat titles, message previews, media, phone numbers, usernames, linked channels, bio).
- **Per-Account Ghost Mode**: Prevent read receipts for messages/stories, suppress `online` and `typing...` statuses, mark read only on interaction, and keep deleted messages or edit history locally.
- **Advanced Tweaks**: Disable heavy NFT gift rendering (`useIsNftGiftsDisabled`) and configure close-to-tray behavior.

### [+] Visual Engine, Themes & Customization
- **Live Theme Editor**: Real-time HSL color palette tailoring, per-element border radii, frosted acrylic blur/glare/refraction, chat width modes, message alignment, and Bezier animation presets.
- **Built-in Themes & Live Wallpapers**: Includes `eth` and docked `telegram-desktop` Night layout, resizable right info column, and seamless photo/video wallpapers (`.mp4`, `.webm`, `.gif`, `.png`, `.jpg`, `.webp`).

### [+] Sandboxed Plugins & Security
- **Isolated Plugin Runtime**: Plugins run inside sandboxed `iframe` containers over `MessageChannel` with granular permissions, dedicated settings UI, and automatic `Safe Mode` crash recovery.
- **Hardened Security**: Encrypted proxy secrets in `ethernet-settings.json` (Windows DPAPI / Linux AEAD), strict `app://` CSP/CORS isolation, HTTPS TLS 1.2+ pinning/allowlists, SSRF protection, and ZIP-Slip/Zip-Bomb guards.

---

## :: Installation

### Recommended: Ethernet Installer
Download `ethernet-installer.exe` from the [Releases](https://github.com/imsosha/ethernet/releases) page:
- Fetches official releases (`stable`, `beta`, `nightly`) and verifies **SHA-256** checksums before extracting.
- Automatically preserves your `ethernet-settings.json`, custom `themes/`, `wallpapers/`, `plugins/`, and downloaded local AI models (`translations/`, `transcriptions/`) on every update.

### Portable / Manual Archives
- **Windows (`ethernet-v3.0.0-windows-x64.zip`)**: Extract anywhere and launch `ethernet.exe` (or run standalone `Ethernet-Windows-x64.exe`).
- **Linux (`.AppImage` / `.deb`)**: Available in GitHub Releases via the automated build workflow.

---

## :: Building from Source

### Prerequisites
- **Node.js**: `>= 24.11` (npm `>= 11.x`)
- **Rust**: `stable` toolchain (`cargo`, `rustc`)
- **Platform deps**: WebView2 Runtime (Windows) or `libwebkit2gtk-4.1-dev` + Tauri Linux system libraries (Linux)

### 1. Build Frontend & Run Release Binary
```bash
git clone https://github.com/imsosha/ethernet.git
cd ethernet/ethernet/client
npm ci
npm run app:build

cd ../telegram-tauri/src-tauri
cargo build --release
```

### 2. Package Windows Release (`ethernet-release-v1`)
```powershell
cd ethernet/ethernet
.\scripts\build-release.ps1 -Version "3.0.0"
```
Outputs are written to `release/` (`ethernet-v<VERSION>-windows-x64.zip`, `Ethernet-Windows-x64.exe`, `ethernet-installer.exe`, `checksums.sha256`, `release-manifest.json`).

---

## :: Project Structure

```text
ethernet/
+-- client/                     # Web Z frontend, UI settings, workers (Bergamot/Whisper), loader
|   +-- assets-bundle/          # Default bundled settings & themes
|   +-- electron/               # Runtime overlay UI (loader.js, tray-menu, notifications, SMTC script)
|   +-- src/                    # Application components, hooks, translator/transcriber utilities
|   +-- package.json
+-- telegram-tauri/
|   +-- src-tauri/              # Tauri 2.0 Rust backend (protocol, proxy/MTProto bridges, security, AI downloaders)
+-- themes/                     # Built-in CSS themes (eth.css, telegram-desktop.css)
+-- packages/                   # Sample .eth theme/plugin bundles
+-- plugins/                    # User-installed plugins directory
+-- wallpapers/                 # User live wallpapers directory
+-- scripts/                    # Release packaging & helper scripts
+-- docs/                       # Architecture, release spec, icons, logo GIF generator
+-- ethernet-settings.json      # Default client configuration
+-- README.md                   # English documentation
+-- README.ru.md                # Russian documentation
```

For architecture and customization details, see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/THEMES_AND_PLUGINS.md](docs/THEMES_AND_PLUGINS.md), and [docs/RELEASE_FORMAT.md](docs/RELEASE_FORMAT.md).

---

## :: License & Credits

- Licensed under the [GNU General Public License v3.0 (GPL-3.0)](LICENSE).
- Based on [Telegram Web A / Web Z](https://github.com/Ajaxy/telegram-tt) by Denis Olshin and the Telegram community.
- This is an independent client and is not affiliated with, endorsed by, or sponsored by Telegram FZ-LLC.
