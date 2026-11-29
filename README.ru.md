<p align="center">
  <img src="ethernet/docs/ethernet-logo.gif" width="560" alt="Ethernet" />
</p>

<h1 align="center">Ethernet</h1>

<p align="center">
  <b>Десктопный клиент Telegram на Tauri 2.0 + Rust + Web Z, standalone-установщик и архив прошлой версии.</b>
</p>

<p align="center">
  <a href="README.md">English</a> |
  <b>Русский</b>
</p>

---

## :: Структура репозитория

- **[`ethernet/`](ethernet/)** -- актуальный десктопный клиент Telegram **v3.0** на базе **Tauri 2.0 + Rust + Web Z** (протокол `app://`, встроенные прокси / MTProto / WebSocket-мосты, оффлайн-переводчик Bergamot WASM, оффлайн-транскрибация Whisper ONNX, Privacy Mode, Ghost Mode, темы и песочница плагинов). Подробнее в [`ethernet/README.ru.md`](ethernet/README.ru.md).
- **[`ethernet-installer/`](ethernet-installer/)** -- standalone-установщик и апдейтер **Ethernet** на Tauri 2.0 (получает сборки из GitHub Releases, проверяет SHA-256 и доверенные домены, сохраняет `ethernet-settings.json`, `themes/`, `wallpapers/`, `plugins/`, `translations/` и `transcriptions/`).
- **[`archive/`](archive/)** -- архив предыдущей Electron-версии клиента.

---

## :: Быстрая сборка

### Клиент (`ethernet/`)
```bash
cd ethernet/client
npm ci
npm run app:build

cd ../telegram-tauri/src-tauri
cargo build --release
```

Для автоматической упаковки релиза под Windows в папку `release/`:
```powershell
cd ethernet
.\scripts\build-release.ps1 -Version "3.0.0"
```

### Установщик (`ethernet-installer/`)
```bash
cd ethernet-installer/src-tauri
cargo build --release
```
