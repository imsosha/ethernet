const btnOpen = document.getElementById('btn-open');
const btnToggleNotifs = document.getElementById('btn-toggle-notifs');
const iconBellOn = document.getElementById('icon-bell-on');
const iconBellOff = document.getElementById('icon-bell-off');
const btnQuit = document.getElementById('btn-quit');

const isRu = (navigator.language || 'ru').toLowerCase().startsWith('ru');
const TEXTS = isRu ? {
  open: 'Открыть ethernet',
  disableNotif: 'Отключить уведомления',
  enableNotif: 'Включить уведомления',
  quit: 'Выход',
} : {
  open: 'Open ethernet',
  disableNotif: 'Mute notifications',
  enableNotif: 'Enable notifications',
  quit: 'Quit ethernet',
};

btnOpen.title = TEXTS.open;
btnOpen.setAttribute('aria-label', TEXTS.open);
btnQuit.title = TEXTS.quit;
btnQuit.setAttribute('aria-label', TEXTS.quit);

function applyState(state) {
  const disabled = Boolean(state && state.notificationsDisabled);
  iconBellOn.style.display = disabled ? 'none' : '';
  iconBellOff.style.display = disabled ? '' : 'none';
  btnToggleNotifs.classList.toggle('is-muted', disabled);
  const label = disabled ? TEXTS.enableNotif : TEXTS.disableNotif;
  btnToggleNotifs.title = label;
  btnToggleNotifs.setAttribute('aria-label', label);
}

function invokeTauri(cmd, args) {
  const payload = args || {};
  if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {
    return window.__TAURI_INTERNALS__.invoke(cmd, payload);
  }
  if (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function') {
    return window.__TAURI__.core.invoke(cmd, payload);
  }
  if (window.__TAURI__ && typeof window.__TAURI__.invoke === 'function') {
    return window.__TAURI__.invoke(cmd, payload);
  }
  return Promise.reject(new Error('Tauri IPC unavailable'));
}

function hasTauriBridge() {
  return Boolean(
    window.__TAURI_INTERNALS__
    || (window.__TAURI__ && window.__TAURI__.core)
    || (window.__TAURI__ && typeof window.__TAURI__.invoke === 'function')
  );
}

let isQuitting = false;
let lastActionAt = 0;

function runPrimaryAction(fn) {
  const now = Date.now();
  if (now - lastActionAt < 180) return;
  lastActionAt = now;
  fn();
}

function bindMenuButton(el, handler) {
  el.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    runPrimaryAction(handler);
  });
  el.addEventListener('click', (e) => {
    e.preventDefault();
    // Keyboard activation (Enter / Space) dispatches click with detail === 0
    if (e.detail === 0) {
      runPrimaryAction(handler);
    }
  });
}

function getBridge() {
  if (window.trayBridge) {
    return window.trayBridge;
  }
  if (hasTauriBridge()) {
    return {
      initState: () => invokeTauri('tray_get_state')
        .then(applyState)
        .catch((err) => console.error('[ethernet:tray-menu] tray_get_state failed:', err)),
      onSetState: (cb) => {
        const ev = window.__TAURI__ && window.__TAURI__.event;
        if (ev && typeof ev.listen === 'function') {
          ev.listen('ethernet:tray-state', (e) => cb(e.payload))
            .catch((err) => console.error('[ethernet:tray-menu] listen failed:', err));
        }
      },
      actionOpen: () => invokeTauri('tray_open')
        .catch((err) => console.error('[ethernet:tray-menu] tray_open failed:', err)),
      actionToggleNotifs: () => invokeTauri('tray_toggle_notifs')
        .then(applyState)
        .catch((err) => console.error('[ethernet:tray-menu] tray_toggle_notifs failed:', err)),
      actionQuit: () => {
        if (isQuitting) return;
        isQuitting = true;
        invokeTauri('tray_quit').catch((err) => {
          isQuitting = false;
          console.error('[ethernet:tray-menu] tray_quit failed:', err);
        });
      },
    };
  }
  if (typeof require === 'function') {
    const { ipcRenderer } = require('electron');
    return {
      onSetState: (cb) => ipcRenderer.on('tray:set-state', (_e, data) => cb(data)),
      actionOpen: () => ipcRenderer.send('tray:action-open'),
      actionToggleNotifs: () => ipcRenderer.send('tray:action-toggle-notifs'),
      actionQuit: () => ipcRenderer.send('tray:action-quit'),
    };
  }
  return null;
}

const bridge = getBridge();
if (bridge) {
  if (bridge.initState) {
    bridge.initState();
    window.addEventListener('focus', () => bridge.initState());
  }
  if (bridge.onSetState) bridge.onSetState(applyState);
  bindMenuButton(btnOpen, () => bridge.actionOpen());
  bindMenuButton(btnToggleNotifs, () => bridge.actionToggleNotifs());
  bindMenuButton(btnQuit, () => bridge.actionQuit());
} else {
  applyState({ notificationsDisabled: false });
}
