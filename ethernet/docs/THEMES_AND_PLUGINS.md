# Руководство по Темам и Плагинам Ethernet v3
> **Актуальная спецификация Theme Engine v3, CSS-переменных, изолированной песочницы плагинов (`sandbox="allow-scripts"` + RPC), модели разрешений (`@permissions`), Runtime API и инструкций для нейросетей (LLM).**

---

## Оглавление
1. [Введение (Ethernet v3)](#1-введение-ethernet-v3)
2. [Система Тем (Theme Engine)](#2-система-тем-theme-engine)
   - [2.1. Форматы тем и изоляция состояния (`.css` / `.eth`)](#21-форматы-тем-и-изоляция-состояния-css--eth)
   - [2.2. Полная таблица CSS-переменных и настроек мода](#22-полная-таблица-css-переменных-и-настроек-мода)
   - [2.3. Метаданные темы, SVG-иконки и встроенные плагины](#23-метаданные-темы-svg-иконки-и-встроенные-плагины)
   - [2.4. Система обоев (MP4 / WebM / Image / Color)](#24-система-обоев)
   - [2.5. Пример актуальной темы Ethernet v3](#25-пример-актуальной-темы-ethernet-v3)
3. [Система Плагинов (Opaque-Origin Sandbox & Runtime API)](#3-система-плагинов-opaque-origin-sandbox--runtime-api)
   - [3.1. Структура, метаданные и экран «Настройки плагинов»](#31-структура-метаданные-и-экран-настройки-плагинов)
   - [3.2. Изоляция песочницы и модель разрешений (`@permissions`)](#32-изоляция-песочницы-и-модель-разрешений-permissions)
   - [3.3. Объект `window.ethernet` и `desktop.ipc` (`window.desktopBridge`)](#33-объект-windowethernet-и-desktopipc-windowdesktopbridge)
   - [3.4. События, перехват обновлений (`api`) и доступ к `store`](#34-события-перехват-обновлений-api-и-доступ-к-store)
   - [3.5. Пользовательский UI настроек плагина и SMTC-медиа](#35-пользовательский-ui-настроек-плагина-и-smtc-медиа)
   - [3.6. Рабочие примеры плагинов v3](#36-рабочие-примеры-плагинов-v3)
4. [Инструкции для Нейросетей (LLM Guide)](#4-инструкции-для-нейросетей-llm-guide)
   - [4.1. Правила генерации для ИИ](#41-правила-генерации-для-ии)
   - [4.2. Готовые системные промпты](#42-готовые-системные-промпты)

---

## 1. Введение (Ethernet v3)

Клиент **Ethernet v3** (Tauri 2.0 / Web Z) разделяет кастомизацию на два уровня:
- **Темы и Theme Settings (`Настройки темы`)** управляют цветами, скруглениями, стеклом (blur/glare/refraction), кривыми анимаций, шириной чата, выравниванием сообщений, масштабом интерфейса (`--ui-scale`), боковой панелью эмодзи (`--emoji-sidebar`), режимом профиля, скрытием тайтлбара и живыми обоями. При переключении тем состояние полностью изолируется: флаги вроде `--animations-disabled: true` или `--emoji-sidebar: true` из предыдущей темы автоматически сбрасываются.
- **Плагины** выполняются в изолированном `<iframe sandbox="allow-scripts">` с непрозрачным origin (`null`) без прямого доступа к DOM или Tauri IPC главного окна, взаимодействуя с клиентом строго через `postMessage` RPC с проверкой гранулярных прав (`@permissions`). Настройки каждого плагина и переключатели прав собраны на отдельном экране **Настройки плагинов**.

---

## 2. Система Тем (Theme Engine)

### 2.1. Форматы тем и изоляция состояния (`.css` / `.eth`)
1. **Классический CSS (`.css`)** — блок `:root { ... }` с переменными, метаданными в комментариях и опциональным блоком пользовательских правил ниже `:root` (сохраняется как `customCss`).
2. **Универсальный пакет (`.eth`, `.json`, `.eth-theme`)** — JSON со схемой `format: "ethernet-v1"`:
   - `type: "theme" | "plugin" | "bundle"`
   - `css`, `mod`, `wallpaper`, `colorScheme`, `icon`, массив зависимых плагинов `plugins: [...]`.
   - При импорте тема сохраняется в `themes/`, а зависимые плагины — в `plugins/<id>/` с привязкой `themeDependency` / `requiredForTheme`.

> Переменные из `:root` автоматически разворачиваются на корневые и колоночные слои (`#LeftColumn`, `#MiddleColumn`, `#RightColumn`, `#FoldersSidebar`, `#Settings`, `.component-theme-*`) с `!important`.

---

### 2.2. Полная таблица CSS-переменных и настроек мода

#### Цветовая палитра (стандарт v3)
| Переменная | Описание | Базовое значение v3 (`eth`) |
| :--- | :--- | :--- |
| `--color-background` | Основной фон окон, карточек и панелей (синхронизирует `--theme-background-color` и фон подложек цитат) | `#181818` |
| `--color-background-secondary` | Вторичный фон, подложки и фон **входящих** сообщений | `#1d1d1d` |
| `--color-background-secondary-accent` | Акцентный вторичный фон (островки, ховер-блоки) | `#292c33` |
| `--color-background-compact-menu` | Полупрозрачный фон контекстных меню | `color-mix(in srgb, #1d1d1d 92%, transparent)` |
| `--color-background-sidebar` | Фон левой колонки (в движке привязывается к `--color-background`) | `#181818` |
| `--color-background-selected` | Фон выбранного элемента списка / меню | `#2a2e37` |
| `--color-background-own` | Фон пузырей **исходящих (своих)** сообщений | `#212021` |
| `--color-chat-active` | Фон активного чата в левом списке | `#262627` |
| `--color-chat-hover` / `--color-interactive-hover` | Подсветка при наведении | `rgba(255, 255, 255, 0.08)` |
| `--color-primary` | Главный акцентный цвет (автоматически вычисляет `-rgb`, `-shade`, `-tint`, `--accent-color`) | `#e65c98` / `#ff65a9` |
| `--color-send-button` | Цвет кнопки отправки | `#bcbcbc` |
| `--color-icon-buttons` | Цвет иконок кнопок | `#ffffff` |
| `--color-text` | Основной цвет текста | `#e7e7e7` |
| `--color-text-secondary` | Вторичный текст (время, статусы, подписи) | `#b8b8b8` |
| `--color-links` | Ссылки и имена пользователей | `#e2e2e2` |
| `--color-text-meta-colored` | Цвет галочек прочтения (`✓✓`) | `#cccccc` |
| `--color-message-meta-own` | Цвет времени на исходящих сообщениях (legacy `#4fae4e` автоматически заменяется) | `#cccccc` |
| `--color-borders` / `--color-dividers` | Контуры и разделители | `#2a2d34` / `#24272e` |

#### Скругления (Radii)
| Переменная | Описание | Пример |
| :--- | :--- | :--- |
| `--border-radius-ui` | Базовый радиус интерфейса (`default`, `island`, `modal`, `pane`) | `16px` |
| `--border-radius-topbar` | Скругление верхней панели и плавающего плеера | `24px` |
| `--border-radius-folders-sidebar` | Скругление панели папок (`rem` или `px`) | `1.5rem` |
| `--border-radius-messages` | Скругление пузырей сообщений | `16px` |
| `--border-radius-buttons` | Скругление кнопок | `12px` |
| `--border-radius-input` | Скругление поля ввода сообщений | `24px` |
| `--border-radius-avatars` | Скругление аватарок (`50%` — круг, `22%` — сквиркл) | `50%` |

#### Стекло (Glassmorphism), анимации и раскладка v3
| Переменная | Описание | Допустимые значения |
| :--- | :--- | :--- |
| `--blur-strength` / `--blur-glare` / `--blur-refraction` | Сила размытия (`px`), блик (`%`), преломление (`%`) | `20px` / `40%` / `60%` |
| `--blur-sidebar` / `--blur-header` / `--blur-bubbles` / `--blur-menus` | Зоны применения блюра (строго `true` или `false`) | `true` \| `false` |
| `--animations-disabled` | Полное отключение анимаций (если не задана, считается `false`) | `true` \| `false` |
| `--animation-duration` | Длительность переходов (`ms`) | `90ms` .. `600ms` |
| `--animation-curve` | 4 числа Безье **без** обёртки `cubic-bezier(...)` | `0.03, 0.97, 0.19, 0.99` |
| `--ethernet-disable-snap-effect` | Отключить рассыпание удаляемых сообщений (алиас `--hermes-disable-snap-effect`) | `true` \| `false` |
| `--chat-width` | Ширина ленты чата (`data-chat-width`) | `default` \| `wide` \| `full` |
| `--message-align-own` / `--message-align-other` | Выравнивание своих и чужих сообщений | `left` \| `center` \| `right` |
| `--profile-open-mode` | Открытие профиля справа (`data-profile-mode`) | `shift` \| `overlay` |
| `--media-message-width` | Ширина медиа-сообщений и альбомов | `standard` \| `wide` \| `full` |
| `--ui-scale` | Масштаб окна приложения (`75%`–`150%`, применяется к нативному zoom) | `100%` |
| `--emoji-sidebar` | Боковая панель стикеров/эмодзи (`data-emoji-sidebar`) | `true` \| `false` |
| `--hide-titlebar` | Скрытие верхнего заголовка окна (`data-hide-titlebar`) | `true` \| `false` |

---

### 2.3. Метаданные темы, SVG-иконки и встроенные плагины

В начале `.css`-файла поддерживаются директивы:
```css
/* Ethernet Telegram Theme: Velvet Pink */
/* @name Velvet Pink */
/* @author Ethernet Community */
/* @version 3.0.0 */
/* @colorScheme dark */
/* @description Темная минималистичная тема v3 */
/* @icon <svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="currentColor" d="M12 2L2 7l10 5 10-5-10-5z"/></svg> */
/* @wallpaper {"file":"velvet.mp4","kind":"video","slug":"velvet"} */
```
- `/* @colorScheme dark | light */` задаёт базовый режим (`theme-dark` / `theme-light`).
- Всё валидное CSS-оформление после закрывающей скобки первого `:root { ... }` сохраняется в `customCss` и монтируется в `#ethernet-theme-custom-style`.

---

### 2.4. Система обоев
Обои привязываются к конкретной теме (`themeWallpapers` в `ethernet-settings.json` и каталог `wallpapers/`):
- **Видео (`mp4`, `webm`)**: аппаратно-ускоренное зацикленное воспроизведение без звука через `/ethernet/wallpapers/<file>`.
- **Графика (`png`, `jpg`, `webp`, `gif`)**: файлы в `wallpapers/` или безопасные `data:image/*` URI.
- **Сплошной цвет (`color`)**: `#HEX` или `rgb(...)` через `--custom-background: linear-gradient(#181818, #181818);`.

---

### 2.5. Пример актуальной темы Ethernet v3
```css
/* Ethernet Telegram Theme: Ethernet v3 */
/* @name Ethernet v3 */
/* @author imsosha */
/* @version 3.0.0 */
/* @colorScheme dark */

:root {
  --color-background: #181818;
  --theme-background-color: #181818;
  --color-background-secondary: #1d1d1d;
  --color-background-secondary-accent: #292c33;
  --color-background-sidebar: #181818;
  --color-background-selected: #2a2e37;
  --color-background-own: #212021;
  --color-chat-active: #262627;
  --color-primary: #e65c98;
  --color-send-button: #bcbcbc;
  --color-icon-buttons: #ffffff;
  --color-text: #e7e7e7;
  --color-text-secondary: #b8b8b8;
  --color-links: #e2e2e2;
  --color-text-meta-colored: #cccccc;
  --color-message-meta-own: #cccccc;
  --color-borders: #2a2d34;
  --color-dividers: #24272e;

  --border-radius-ui: 16px;
  --border-radius-topbar: 24px;
  --border-radius-folders-sidebar: 1.5rem;
  --border-radius-messages: 16px;
  --border-radius-buttons: 12px;
  --border-radius-input: 24px;
  --border-radius-avatars: 50%;

  --blur-strength: 20px;
  --blur-glare: 40%;
  --blur-refraction: 60%;
  --blur-sidebar: true;
  --blur-header: false;
  --blur-bubbles: true;
  --blur-menus: false;

  --animation-duration: 90ms;
  --animation-curve: 0.03, 0.97, 0.19, 0.99;
  --chat-width: wide;
  --message-align-own: left;
  --message-align-other: left;
  --profile-open-mode: shift;
  --media-message-width: standard;
  --ui-scale: 100%;
  --emoji-sidebar: false;
}
```

---

## 3. Система Плагинов (Opaque-Origin Sandbox & Runtime API)

### 3.1. Структура, метаданные и экран «Настройки плагинов»
Каждый плагин находится в `plugins/<plugin_id>/` и состоит из `manifest.json` + `index.js` (IIFE `(function () { 'use strict'; ... })();`).
```javascript
/**
 * @name My Plugin
 * @description Краткое описание функциональности
 * @version 1.0.0
 * @author User
 * @icon <svg viewBox="0 0 24 24"><path fill="currentColor" d="..."/></svg>
 * @themeDependency Ethernet v3
 * @permissions dom.style, storage.local, ui.toast
 */
```
В **Ethernet v3** появился отдельный экран **Настройки плагинов** (иконка Asterisk в меню «Плагины»), где для каждого плагина создаётся собственная карточка с:
- краткими переключателями всех запрашиваемых прав (`grantedPermissions`);
- интерактивными настройками самого плагина, зарегистрированными через `registerSettingsView`.

---

### 3.2. Изоляция песочницы и модель разрешений (`@permissions`)
Плагины запускаются внутри скрытого `<iframe sandbox="allow-scripts">` с непрозрачным origin (`null`). Внутри iframe отсутствует доступ к `parent`/`top`, `window.ethernetDesktop` и `localStorage` главного окна; любые внешние вызовы идут через сериализованный `postMessage` RPC с проверкой выданных прав:

| Разрешение | Уровень | Что разрешает в v3 | Поведение без права |
| :--- | :--- | :--- | :--- |
| `dom.style` | Обычное | `addStyle(css, styleId)` — инъекция санитизированного CSS в главное окно | Игнорируется, возвращает `null` |
| `storage.local` | Обычное | `storage.get/set/remove/clear` (изолированное хранилище плагина) | `get` возвращает `fallback`, записи игнорируются |
| `events.keyboard` | Обычное | `on('keydown', cb)` — глобальные хоткеи из главного окна | Подписка не срабатывает |
| `ui.toast` | Обычное | `toast(message \| { message, title? })` — уведомления в интерфейсе | Возвращает `false` |
| `telegram.store` | **Опасное** | Снимок `store.getGlobal()`, `store.getActions().showNotification(...)`, `store.subscribe(...)` | Возвращает `{}` |
| `telegram.updates` | **Опасное** | `api.onUpdate(cb)` и `api.afterUpdate(cb)` — поток входящих событий MTProto | Хуки не получают события |
| `network.intercept` | **Опасное** | `api.onRequest((method, args) => ...)` — аудит исходящих API-вызовов | Хук не регистрируется |
| `network.raw` | **Опасное** | Декларативный маркер для внешних сетевых запросов / инспектора | Блокируется политикой безопасности |
| `desktop.ipc` | **Опасное** | Доступ к allowlisted-мосту `window.desktopBridge` / `window.tauri` | Объект не монтируется |
| `credentials` | **Опасное** | Доступ к чувствительным полям в отфильтрованном снимке стора | Поля `*auth*`, `*token*`, `session*` вырезаются из снимка |
| `media.system` | **Опасное** | Чтение и управление системным медиаплеером Windows (SMTC) через `ethernet.media` | `Promise.reject('Permission denied')` |

> **Безопасный режим (Safe Mode):** необработанная ошибка плагина автоматически активирует Safe Mode, сохраняет стек ошибки (`Crash Alert`) и приостанавливает запуск плагинов до отключения Safe Mode пользователем.

---

### 3.3. Объект `window.ethernet` и `desktop.ipc` (`window.desktopBridge`)

```javascript
const {
  id,                   // string — идентификатор плагина
  version,              // string — версия Plugin API ("0.2.0")
  hasPermission,        // (perm: string) => boolean
  storage,              // { get(key, fallback), set(key, val), remove(key), clear() }
  toast,                // (msg | { message, title? }) => boolean
  addStyle,             // (css: string, styleId?: string) => { dataset, id } | null
  log,                  // (...args) => void
  on,                   // (event, cb) => unsubscribeFn
  off,                  // (event, cb) => void
  emit,                 // (event, data?) => void
  onDestroy,            // (cb: () => void) => void
  registerSettingsView, // (renderFn: (container: HTMLElement) => void) => void
  refreshSettingsView,  // () => void
  media,                // { getSystemState(): Promise<...>, controlSystem(action, value): Promise<...> }
  api,                  // { beforeRequest, onRequest, onUpdate, afterUpdate }
  store                 // { getGlobal(), setGlobal(), getActions(), subscribe(cb) }
} = window.ethernet;
```

При выданном `desktop.ipc` также доступен замороженный мост `window.desktopBridge` (и алиас `window.tauri`) с безопасным белым списком команд:
- `invoke(cmd, args)` (только разрешённые команды: `mod_get`, `themes_list`, `network_geo_info`, `media_get_system_state`, `get_process_memory_stats`, `show_notification`)
- короткие методы: `modGet()`, `themesList()`, `networkGeoInfo()`, `mediaGetSystemState()`, `getProcessMemoryStats()`, `showNotification(payload)`.

---

### 3.4. События, перехват обновлений (`api`) и доступ к `store`

- `api.onRequest((method, args) => { ... })` — наблюдение за исходящими методами Telegram API (`network.intercept`).
- `api.onUpdate((update) => { ... })` и `api.afterUpdate((update) => { ... })` — реакция на входящие апдейты (`updateEditMessage`, `updateDeleteMessages`, `updateUserStatus` и др., требует `telegram.updates`).
- *Примечание про песочницу:* из-за асинхронной природы `postMessage` между iframe-песочницей и главным потоком `api.beforeRequest` внутри iframe является безопасной заглушкой (используйте `api.onRequest` для аудита и `api.onUpdate` / `afterUpdate` для обработки событий).
- `store.getGlobal()` возвращает санитизированный снимок состояния (`currentUserId`, `chats`, `users`, активные настройки), а `store.getActions().showNotification({ message })` позволяет показать уведомление внутри клиента.

---

### 3.5. Пользовательский UI настроек плагина и SMTC-медиа

Поскольку плагин работает внутри iframe, переданный в `registerSettingsView((container) => { ... })` контейнер сериализуется в безопасный снимок (`<button>`, `<input>`, `<label>`, `<div>`, `<span>`, `<p>`) и рендерится нативно внутри карточки плагина на экране **Настройки плагинов** с пробросом `onclick` / `onchange` событий обратно в плагин:

```javascript
registerSettingsView((container) => {
  const enabled = storage.get('compactSidebar', false);

  const btn = document.createElement('button');
  btn.className = 'Button primary smaller';
  btn.textContent = enabled ? 'Компактный список: ВКЛ' : 'Компактный список: ВЫКЛ';
  btn.onclick = () => {
    storage.set('compactSidebar', !enabled);
    applyStyles();
    refreshSettingsView();
  };
  container.appendChild(btn);
});
```

Через `media` (требует `media.system`) плагин может читать текущий трек Windows SMTC (`active`, `title`, `artist`, `album`, `app`, `status`, `position`, `duration`, `thumbnail`) и отправлять команды `play` | `pause` | `toggle` | `next` | `prev`.

---

### 3.6. Рабочие примеры плагинов v3

#### Пример: Адаптивный режим + настройки + горячая клавиша
```javascript
/**
 * @name Quick Focus
 * @description Затемняет боковую панель по Ctrl+Shift+F и добавляет тумблер в Настройки плагинов
 * @version 1.1.0
 * @author Ethernet Community
 * @permissions dom.style, events.keyboard, storage.local, ui.toast
 */
(function () {
  'use strict';
  const { storage, addStyle, toast, on, registerSettingsView, refreshSettingsView, onDestroy } = window.ethernet;

  function syncStyle() {
    const active = Boolean(storage.get('focusEnabled', false));
    addStyle(active ? '#LeftColumn { opacity: 0.48 !important; transition: opacity .2s ease; }' : '', 'quick-focus-css');
  }

  registerSettingsView((container) => {
    const active = Boolean(storage.get('focusEnabled', false));
    const btn = document.createElement('button');
    btn.className = 'Button primary smaller';
    btn.textContent = active ? 'Фокус-режим: ВКЛ' : 'Фокус-режим: ВЫКЛ';
    btn.onclick = () => {
      storage.set('focusEnabled', !active);
      syncStyle();
      refreshSettingsView();
      toast(!active ? 'Фокус-режим включён' : 'Фокус-режим выключен');
    };
    container.appendChild(btn);
  });

  const offKey = on('keydown', ({ key, ctrl, shift }) => {
    if (ctrl && shift && String(key).toLowerCase() === 'f') {
      const next = !storage.get('focusEnabled', false);
      storage.set('focusEnabled', next);
      syncStyle();
      refreshSettingsView();
    }
  });

  syncStyle();
  onDestroy(() => {
    if (offKey) offKey();
    addStyle('', 'quick-focus-css');
  });
})();
```

---

## 4. Инструкции для Нейросетей (LLM Guide)

### 4.1. Правила генерации для ИИ
1. **Темы:** используйте блок `:root { ... }` с реальными переменными v3 (`--color-*`, `--border-radius-*`, `--blur-*` как `true`/`false`, `--animation-duration` в `ms`, `--animation-curve` из 4 чисел без `cubic-bezier()`, опционально `--ui-scale`, `--emoji-sidebar`, `/* @colorScheme dark|light */`). Не используйте `#4fae4e` для `--color-message-meta-own`.
2. **Плагины:** объявляйте все нужные `@permissions` из актуального списка (`dom.style`, `storage.local`, `events.keyboard`, `ui.toast`, `telegram.store`, `telegram.updates`, `network.intercept`, `network.raw`, `desktop.ipc`, `credentials`, `media.system`), оборачивайте код в `(function () { 'use strict'; ... })();` и очищайте стили/таймеры в `onDestroy(...)`.
3. **Настройки плагина:** используйте стандартные HTML-узлы (`div`, `span`, `p`, `label`, `button`, `input`) с `.onclick` / `.onchange` внутри `registerSettingsView(container)` + `refreshSettingsView()` — они безопасно проксируются из iframe-песочницы на экран «Настройки плагинов».
4. **Запреты:** не используйте `eval`, `new Function`, `require`, `process.*`, `window.parent`, `alert/confirm/prompt`.

---

### 4.2. Готовые системные промпты

#### Промпт для генерации темы v3
```markdown
Ты — дизайнер интерфейсов Ethernet Telegram Client v3.
Создай тему в формате CSS с шапкой (@name, @author, @version, @colorScheme dark|light) и блоком :root.
Используй переменные:
- Цвета: --color-background, --color-background-secondary, --color-background-sidebar, --color-background-own, --color-chat-active, --color-primary, --color-send-button, --color-icon-buttons, --color-text, --color-text-secondary, --color-links, --color-text-meta-colored, --color-message-meta-own, --color-borders, --color-dividers
- Скругления: --border-radius-ui, --border-radius-topbar, --border-radius-folders-sidebar, --border-radius-messages, --border-radius-buttons, --border-radius-input, --border-radius-avatars
- Стекло и анимации: --blur-strength, --blur-glare, --blur-refraction, --blur-sidebar, --blur-header, --blur-bubbles, --blur-menus (true|false), --animation-duration (ms), --animation-curve (4 числа без cubic-bezier), --ui-scale (100%), --emoji-sidebar (false)
```

#### Промпт для генерации плагина v3
```markdown
Ты — разработчик плагинов Ethernet Telegram Client v3.
Плагин исполняется в изолированном <iframe sandbox="allow-scripts"> через RPC.
Обязательная шапка:
/**
 * @name Plugin Name
 * @description Краткое описание
 * @version 1.0.0
 * @author Author
 * @permissions dom.style, storage.local, ui.toast
 */
Доступные разрешения: dom.style, storage.local, events.keyboard, ui.toast, telegram.store, telegram.updates, network.intercept, network.raw, desktop.ipc, credentials, media.system.
Внутри IIFE используй: const { id, version, hasPermission, storage, toast, addStyle, log, on, off, emit, onDestroy, registerSettingsView, refreshSettingsView, media, api, store } = window.ethernet;
Для UI в разделе «Настройки плагинов» используй registerSettingsView(container) с button/input/label/div/span и refreshSettingsView().
Запрещены eval, new Function, require, process.*, alert.
```
