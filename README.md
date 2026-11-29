<p align="center">
  <img src="ethernet/docs/ethernet-logo.gif" width="560" alt="Ethernet" />
</p>

<h1 align="center">Ethernet</h1>

<p align="center">
  <b>Desktop Telegram client on Tauri 2.0 + Rust + Web Z, standalone updater, and legacy archive.</b>
</p>

<p align="center">
  <b>English</b> |
  <a href="README.ru.md">Русский</a>
</p>

---

## :: Repository Layout

- **[`ethernet/`](ethernet/)** -- current **Ethernet v3.0** desktop Telegram client built on **Tauri 2.0 + Rust + Web Z** (native `app://` protocol, hot-swappable proxy & MTProto/WebSocket bridges, offline Bergamot translator, offline Whisper voice/video-note transcription, Privacy Mode, Ghost Mode, themes, sandboxed plugins). See [`ethernet/README.md`](ethernet/README.md).
- **[`ethernet-installer/`](ethernet-installer/)** -- standalone **Ethernet** installer & updater on Tauri 2.0 (fetches GitHub Releases, enforces strict SHA-256 verification and TLS/URL allowlists, preserves `ethernet-settings.json`, `themes/`, `wallpapers/`, `plugins/`, `translations/`, and `transcriptions/`).
- **[`archive/`](archive/)** -- preserved archive of the previous Electron-based client.

---

## :: Quick Build

### Client (`ethernet/`)
```bash
cd ethernet/client
npm ci
npm run app:build

cd ../telegram-tauri/src-tauri
cargo build --release
```

On Windows you can package a full release into `release/` using:
```powershell
cd ethernet
.\scripts\build-release.ps1 -Version "3.0.0"
```

### Installer (`ethernet-installer/`)
```bash
cd ethernet-installer/src-tauri
cargo build --release
```
