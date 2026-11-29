# Ethernet Release Format (`ethernet-release-v1`)

Единый стандарт упаковки и публикации релизов **Ethernet Telegram Client** (репозиторий GitHub: `imsosha/ethernet`) для корректной работы standalone-загрузчика и автообновлений без потери пользовательских данных.

---

## 1. Именование файлов в GitHub Releases

Каждый релиз с тегом `v<VERSION>` (например `v3.0.0`, `v3.1.0-beta.1`) должен прикреплять:

| Файл | Назначение |
| :--- | :--- |
| `ethernet-v<VERSION>-windows-x64.zip` | **Основной пакет (Standard)** для Windows x64 |
| `ethernet-v<VERSION>-windows-x64-<variant>.zip` | Дополнительный вариант сборки (например `lite`, `portable`, `beta`), появляющийся в выпадающем списке загрузчика |
| `checksums.sha256` | Файл контрольных сумм (`<sha256>  <filename>`) — загрузчик проверяет целостность перед распаковкой |
| `release-manifest.json` | Метаданные релиза и перечень вариантов (`format: "ethernet-release-v1"`) |
| `Ethernet-Windows-x64.exe` *(опционально)* | Standalone `.exe` для обратной совместимости со старыми ссылками |

---

## 2. Структура `.zip`-архива

Внутри архива (в корне или в одной общей корневой папке `ethernet-v<VERSION>/`, которую загрузчик разворачивает автоматически):

```text
ethernet-v<VERSION>-windows-x64.zip
├── ethernet.exe                  # Исполняемый бинарник Tauri 2.0
├── release-manifest.json         # Паспорт установленной версии
├── client/
│   ├── dist/                     # Собранный production-бандл (npm run app:build)
│   └── electron/
│       ├── loader.js             # Рантайм тем, модов и песочницы плагинов
│       ├── notifications.html    # Оверлей не-нативных уведомлений
│       ├── notifications.js
│       ├── tray-menu.html        # Попап меню в системном трее
│       └── tray-menu.js
└── themes/
    ├── eth.css                   # Базовые темы комплекта поставки
    └── telegram-desktop.css
```

> **Важно:** В архив **не** включаются `ethernet-settings.json`, `plugins/` (пользовательские плагины) и `wallpapers/`, чтобы чистые релизные сборки не содержали чужих настроек.

---

## 3. Контракт безопасного обновления (`preservePaths`)

При установке поверх существующей папки (или обновлении через `ethernet-installer`) загрузчик **строго сохраняет** пользовательские данные:
- `ethernet-settings.json` — прокси, активная тема, настройки приватности/оптимизаций;
- `wallpapers/` — все загруженные пользователем фото- и видео-обои;
- `plugins/` — установленные плагины и их права;
- `themes/` — существующие файлы тем не перезаписываются; копируются только отсутствующие встроенные темы;
- `translations/`, `transcriptions/` — скачанные локальные модели перевода (Bergamot) и транскрибации (Whisper ONNX).

---

## 4. Схема `release-manifest.json`

```json
{
  "format": "ethernet-release-v1",
  "version": "3.0.0",
  "channel": "stable",
  "publishedAt": "2026-11-28T21:30:00Z",
  "preservePaths": [
    "ethernet-settings.json",
    "wallpapers/",
    "plugins/",
    "themes/",
    "translations/",
    "transcriptions/"
  ],
  "variants": [
    {
      "id": "standard-win64",
      "label": "Windows x64 (Standard)",
      "file": "ethernet-v3.0.0-windows-x64.zip",
      "sha256": "<64-hex>",
      "size": 95000000
    }
  ]
}
```

---

## 5. Сборка релиза

Для автоматической упаковки стандартного релиза используйте скрипт [scripts/build-release.ps1](../scripts/build-release.ps1):

```powershell
# Полная сборка (frontend + Rust release) и упаковка архива + checksums.sha256
.\scripts\build-release.ps1 -Version "3.0.0"

# Только упаковка уже собранных артефактов (например, кастомного варианта)
.\scripts\build-release.ps1 -Version "3.0.0" -Variant "lite" -Channel "beta" -SkipBuild
```

Готовые артефакты сохраняются в `E:\Telegram\release\`.
