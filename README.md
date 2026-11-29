# Ethernet

Репозиторий разделён на три директории:

- **[`ethernet/`](ethernet/)** — актуальный десктопный клиент Telegram на базе **Tauri 2 + Web Z** (встроенные прокси/MTProto/WebSocket bridge, темы и моды, песочница плагинов, локальный переводчик Bergamot WASM, локальная транскрибация Whisper ONNX).
- **[`ethernet-installer/`](ethernet-installer/)** — standalone-установщик и апдейтер **Ethernet** (проверяет GitHub Releases, валидирует SHA-256 контрольные суммы, сохраняет пользовательские настройки, темы, обои, плагины и локальные AI-модели).
- **[`archive/`](archive/)** — архив предыдущей Electron-версии клиента.

## Быстрая сборка из исходников

### Клиент (`ethernet/`)
1. Установите зависимости фронтенда:
   ```bash
   cd ethernet/client
   npm ci
   npm run app:build
   ```
2. Соберите release-бинарник Tauri:
   ```bash
   cd ../telegram-tauri/src-tauri
   cargo build --release
   ```
3. Или используйте готовый скрипт упаковки релиза на Windows:
   ```powershell
   cd ethernet
   .\scripts\build-release.ps1 -Version "3.0.0"
   ```

### Установщик (`ethernet-installer/`)
```bash
cd ethernet-installer/src-tauri
cargo build --release
```
