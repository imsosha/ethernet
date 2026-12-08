// Ethernet Desktop: Tauri 2.0 Desktop Bridge
// Provides window.ethernetDesktop and window.hermesDesktop compatible with Ethernet Web Z

(function () {
  const ethBasePrefix =
    (window.location.pathname.match(/^(\/__eth\/[0-9a-f]{64})(?:\/|$)/i) || [])[1] || '';

  if (typeof window.fetch === 'function') {
    const origFetch = window.fetch.bind(window);
    const sendDebugLog = (msg) => {
      try {
        origFetch(`${ethBasePrefix}/ethernet/debug-log`, {
          method: 'POST',
          body: String(msg || '').slice(0, 900),
        }).catch(() => {});
      } catch {}
    };

    window.fetch = function (input, init) {
      if (ethBasePrefix) {
        if (typeof input === 'string') {
          if (
            (input.startsWith('/ethernet/') || input.startsWith('/hermes/')) &&
            !input.startsWith(ethBasePrefix)
          ) {
            input = ethBasePrefix + input;
          }
        } else if (input instanceof URL) {
          if (
            input.origin === window.location.origin &&
            (input.pathname.startsWith('/ethernet/') || input.pathname.startsWith('/hermes/')) &&
            !input.pathname.startsWith(ethBasePrefix)
          ) {
            const next = new URL(input.toString());
            next.pathname = ethBasePrefix + next.pathname;
            input = next;
          }
        }
      }
      return origFetch.call(this, input, init);
    };

    window.addEventListener('error', (e) => {
      sendDebugLog(`window.error: ${e.message || 'unknown'} @ ${e.filename || ''}:${e.lineno || 0}`);
    });
    window.addEventListener('unhandledrejection', (e) => {
      const reason = e.reason && e.reason.message ? e.reason.message : String(e.reason || 'unknown');
      sendDebugLog(`unhandledrejection: ${reason}`);
    });
    if (typeof console !== 'undefined' && typeof console.error === 'function') {
      const origErr = console.error.bind(console);
      console.error = function (...args) {
        try {
          sendDebugLog(`console.error: ${args.map((a) => (a && a.message) || String(a)).join(' ')}`);
        } catch {}
        return origErr(...args);
      };
    }
    setTimeout(() => {
      try {
        const root = document.getElementById('root');
        const splash = !!document.getElementById('ethernet-splash-instant');
        const shownPath = window.location.pathname.startsWith('/__eth/')
          ? '/__eth/<token>'
          : window.location.pathname;
        sendDebugLog(
          `diag: compat=${window.isCompatTestPassed} rootChildren=${root ? root.children.length : -1} splash=${splash} tauri=${typeof window.__TAURI_INTERNALS__} path=${shownPath}`
        );
      } catch (e) {
        sendDebugLog(`diag_err: ${e && e.message}`);
      }
    }, 3000);
  }
  if (window.__ethernetDesktopBridgeInstalled) return;
  window.__ethernetDesktopBridgeInstalled = true;

  let capturedTauriInvoke = null;

  function invoke(cmd, args) {
    const payload = args || {};
    if (typeof capturedTauriInvoke === 'function') {
      return capturedTauriInvoke(cmd, payload);
    }
    // Tauri 2 native internal IPC function
    if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {
      return window.__TAURI_INTERNALS__.invoke(cmd, payload);
    }
    if (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function' && window.__TAURI__.core.invoke !== invoke) {
      return window.__TAURI__.core.invoke(cmd, payload);
    }
    if (window.__TAURI__ && typeof window.__TAURI__.invoke === 'function' && window.__TAURI__.invoke !== invoke) {
      return window.__TAURI__.invoke(cmd, payload);
    }
    console.error('[bridge] Tauri IPC invoke not available for', cmd);
    return Promise.resolve(null);
  }

  // Intercept optional plugin calls (updater, notifications, fastDOM title updates) to prevent console spam
  function installInvokeInterceptor() {
    function patchTarget(obj) {
      if (!obj || typeof obj.invoke !== 'function' || obj.__ethernetIntercepted) return;
      obj.__ethernetIntercepted = true;
      const originalInvoke = obj.invoke;
      if (!capturedTauriInvoke) {
        capturedTauriInvoke = originalInvoke.bind(obj);
      }
      obj.invoke = function (cmd, args) {
        if (cmd === 'plugin:updater|check' || cmd === 'plugin:updater|download_and_install') {
          return Promise.resolve(null);
        }
        if (cmd === 'plugin:notification|is_permission_granted') {
          return Promise.resolve(true);
        }
        if (cmd === 'plugin:notification|request_permission') {
          return Promise.resolve('granted');
        }
        if (cmd === 'set_window_title') {
          return originalInvoke.call(this, 'set_window_title', args).catch(() => null);
        }
        if (cmd === 'set_notifications_count') {
          return originalInvoke.call(this, 'set_notifications_count', args).catch(() => null);
        }
        return originalInvoke.apply(this, arguments);
      };
    }

    if (window.__TAURI_INTERNALS__) {
      patchTarget(window.__TAURI_INTERNALS__);
    }
    let internalsVal = window.__TAURI_INTERNALS__;
    try {
      Object.defineProperty(window, '__TAURI_INTERNALS__', {
        configurable: true,
        enumerable: true,
        get: () => internalsVal,
        set: (v) => {
          internalsVal = v;
          patchTarget(v);
        },
      });
    } catch {}

    if (window.__TAURI__ && window.__TAURI__.core) {
      patchTarget(window.__TAURI__.core);
    }
  }
  installInvokeInterceptor();

  window.tauri = window.tauri || {};
  window.tauri.checkUpdate = () => Promise.resolve(null);

  // Ensure window.__TAURI__ and window.__TAURI__.core.invoke exist globally
  if (!window.__TAURI__) {
    window.__TAURI__ = {
      core: { invoke },
      invoke,
    };
  } else if (!window.__TAURI__.core) {
    window.__TAURI__.core = { invoke };
  }

  // --- Интеграция тайтлбара для Tauri / WebView2 ---
  function setupTitlebar() {
    const applyFixes = () => {
      if (!document.getElementById('ethernet-tauri-titlebar-fix')) {
        const style = document.createElement('style');
        style.id = 'ethernet-tauri-titlebar-fix';
        style.textContent = `
          /* Настройка областей заголовка для перетаскивания и кнопок */
          #ethernet-titlebar {
            -webkit-app-region: drag !important;
            app-region: drag !important;
          }
          #ethernet-titlebar .ethernet-titlebar-controls {
            -webkit-app-region: no-drag !important;
            app-region: no-drag !important;
            pointer-events: auto !important;
            z-index: 100000 !important;
          }
          #ethernet-titlebar .ethernet-titlebar-btn {
            -webkit-app-region: no-drag !important;
            app-region: no-drag !important;
            pointer-events: auto !important;
            cursor: pointer !important;
            z-index: 100001 !important;
          }
        `;
        (document.head || document.documentElement).appendChild(style);
      }
    };

    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', applyFixes);
    } else {
      applyFixes();
    }

    // Перетаскивание окна за фон заголовка (только если не нажали на кнопку)
    document.addEventListener('mousedown', (e) => {
      const bar = e.target.closest('#ethernet-titlebar');
      if (!bar) return;
      if (e.target.closest('.ethernet-titlebar-controls, button, input, a')) return;
      if (e.button === 0) {
        invoke('window_start_drag');
      }
    });

    // Двойной клик по заголовку — развернуть / восстановить
    document.addEventListener('dblclick', (e) => {
      const bar = e.target.closest('#ethernet-titlebar');
      if (!bar) return;
      if (e.target.closest('.ethernet-titlebar-controls, button, input, a')) return;
      invoke('window_maximize_toggle');
    });

    // Прямой перехват кликов на кнопках окна в фазе capture (работает моментально и гарантированно)
    document.addEventListener('click', (e) => {
      const btn = e.target.closest('.ethernet-titlebar-btn');
      if (!btn) return;
      e.preventDefault();
      e.stopPropagation();

      const id = btn.id;
      if (id === 'ethernet-btn-min') {
        invoke('window_minimize');
      } else if (id === 'ethernet-btn-max') {
        invoke('window_maximize_toggle');
      } else if (id === 'ethernet-btn-close') {
        invoke('window_close');
      }
    }, true);
  }

  setupTitlebar();

  // Фикс скачивания файлов в WebView2:
  // Задерживаем отзыв ТОЛЬКО для активных <a download> Blob URL на 120 секунд,
  // чтобы не держать в ОЗУ все расшифрованные медиа из ленты чатов.
  const activeDownloadBlobUrls = new Set();
  if (typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function' && !URL.__ethernetPatched) {
    const origRevoke = URL.revokeObjectURL;
    URL.revokeObjectURL = function (url) {
      const urlStr = typeof url === 'string' ? url : '';
      if (urlStr && activeDownloadBlobUrls.has(urlStr)) {
        setTimeout(() => {
          activeDownloadBlobUrls.delete(urlStr);
          try { origRevoke.call(URL, url); } catch {}
        }, 120000);
        return;
      }
      return origRevoke.call(URL, url);
    };
    URL.__ethernetPatched = true;
  }

  // Telegram Web устанавливает target='_blank' на <a download="filename">.
  // В WebView2 это приводит к NewWindowRequested и обрыву потока скачивания.
  // Снятие target='_blank' и сохранение элемента в DOM предотвращают обрыв скачивания файлов.
  (function patchAnchorDownload() {
    const trackDownloadBlob = (href) => {
      if (typeof href === 'string' && href.startsWith('blob:')) {
        activeDownloadBlobUrls.add(href);
        setTimeout(() => {
          activeDownloadBlobUrls.delete(href);
        }, 120000);
      }
    };
    try {
      window.__ethernetAnchorPatched = true;
      const origClick = HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click = function () {
        if (this.hasAttribute('download') || this.download) {
          trackDownloadBlob(this.href);
          this.removeAttribute('target');
          this.target = '';
          if (!document.body.contains(this)) {
            this.style.display = 'none';
            document.body.appendChild(this);
            const res = origClick.apply(this, arguments);
            setTimeout(() => {
              try { this.remove(); } catch {}
            }, 30000);
            return res;
          }
        }
        return origClick.apply(this, arguments);
      };

      document.addEventListener('click', (e) => {
        const a = e.target && e.target.closest ? e.target.closest('a[download]') : null;
        if (a) {
          trackDownloadBlob(a.href);
          if (a.target === '_blank') {
            a.removeAttribute('target');
            a.target = '';
          }
        }
      }, true);

      // Перехват window.open для blob и Progressive Download URL
      const isSafeDownloadOpenUrl = (rawUrl) => {
        try {
          const parsed = new URL(String(rawUrl), window.location.href);
          if (parsed.protocol === 'blob:') return true;
          const isHttp = parsed.protocol === 'http:' || parsed.protocol === 'https:';
          return isHttp && parsed.pathname.includes('/download/');
        } catch {
          return false;
        }
      };

      const origWindowOpen = window.open;
      window.open = function(url, target, features) {
        if (url && isSafeDownloadOpenUrl(url)) {
          trackDownloadBlob(String(url));
          const a = document.createElement('a');
          a.href = url;
          a.download = '';
          a.style.display = 'none';
          document.body.appendChild(a);
          a.click();
          setTimeout(() => {
            try { a.remove(); } catch {}
          }, 30000);
          return null;
        }
        return origWindowOpen ? origWindowOpen.apply(this, arguments) : null;
      };
    } catch (err) {
      console.warn('[bridge] patchAnchorDownload error:', err);
    }
  })();

  // F11: Fullscreen toggle
  window.addEventListener('keydown', (e) => {
    if (e.key === 'F11') {
      e.preventDefault();
      invoke('window_fullscreen_toggle').then((nextState) => {
        if (typeof nextState === 'boolean') {
          document.documentElement.classList.toggle('is-fullscreen', nextState);
        }
      });
    }
  });

  const desktopBridge = {
    // --- Темы ---
    themesList: () => invoke('themes_list'),
    themeRead: (name) => invoke('theme_read', { name }),
    themeSave: (name, css, wallpaperInfo) => invoke('theme_save', { name, css, wallpaperInfo }),
    themeDelete: (name) => invoke('theme_delete', { name }),
    themeActivate: (name) => invoke('theme_activate', { name }),

    // --- Плагины ---
    pluginsList: () => invoke('plugins_list'),
    pluginRead: (id) => invoke('plugin_read', { id }),
    pluginSave: (plugin) => invoke('plugin_save', { plugin }),
    pluginDelete: (id) => invoke('plugin_delete', { id }),
    pluginToggle: (id) => invoke('plugin_toggle', { id }),
    pluginSetPermission: (id, permission, granted) => invoke('plugin_set_permission', { id, permission, granted }),
    pluginInspect: (payload) => invoke('plugin_inspect', { payload }),

    // --- Системный медиа-контроль (SMTC) ---
    mediaGetSystemState: () => invoke('media_get_system_state'),
    mediaControlSystem: (action, value) => invoke('media_control_system', { action, value }),

    // --- Служебное ---
    pickFile: (kind) => invoke('pick_file', { kind }),
    saveFile: (payload) => invoke('save_file', { payload }),
    reload: () => window.location.reload(),

    // --- Настройки мода (скругления/блюр/анимации) ---
    modGet: () => invoke('mod_get'),
    modSet: (mod) => invoke('mod_set', { mod, modVal: mod }),

    // --- Обои ---
    wallpaperSetFile: (payload) => invoke('wallpaper_set_file', { payload }),
    wallpaperClear: (themeName) => invoke('wallpaper_clear', { themeName }),

    // --- Управление окном ---
    windowStartDrag: () => invoke('window_start_drag'),
    windowMinimize: () => invoke('window_minimize'),
    windowMaximizeToggle: () => invoke('window_maximize_toggle').then((nextState) => {
      if (typeof nextState === 'boolean') {
        document.documentElement.classList.toggle('is-window-maximized', nextState);
        window.dispatchEvent(new CustomEvent('ethernet:window-maximized-changed', { detail: nextState }));
      }
      return nextState;
    }),
    windowFullscreenToggle: () => invoke('window_fullscreen_toggle').then((nextState) => {
      if (typeof nextState === 'boolean') {
        document.documentElement.classList.toggle('is-fullscreen', nextState);
      }
      return nextState;
    }),
    windowClose: () => invoke('window_close'),
    windowIsMaximized: () => invoke('window_is_maximized'),
    windowSetZoom: (scale) => invoke('window_set_zoom', { scale }),
    onWindowMaximizedChange: (cb) => {
      const handler = (e) => cb(e.detail);
      window.addEventListener('ethernet:window-maximized-changed', handler);
      return () => window.removeEventListener('ethernet:window-maximized-changed', handler);
    },

    // --- Гео-IP ---
    networkGeoInfo: () => invoke('network_geo_info'),
    onNetworkChange: (cb) => {
      const handler = () => cb();
      window.addEventListener('ethernet:network-changed', handler);
      return () => window.removeEventListener('ethernet:network-changed', handler);
    },

    // --- Прокси ---
    proxyGetState: () => invoke('proxy_get_state'),
    proxySave: (proxy) => invoke('proxy_save', { proxy }),
    proxyDelete: (id) => invoke('proxy_delete', { id }),
    proxySetActive: (id) => invoke('proxy_set_active', { id }),
    proxyToggle: (enabled) => invoke('proxy_toggle', { enabled }),
    proxyParseLink: (link) => invoke('proxy_parse_link', { link }),
    proxyTestPing: (proxy) => invoke('proxy_test_ping', { proxy }),
    proxyBypassSet: (enabled, edgeIp) => invoke('proxy_bypass_set', { enabled, edgeIp }),
    proxyBypassTestPing: (edgeIp) => invoke('proxy_bypass_test_ping', { edgeIp }),

    // --- Уведомления ---
    showNotification: (payload) => invoke('show_notification', { payload }),
    onNotificationClick: (cb) => {
      const handler = (e) => cb(e.detail);
      window.addEventListener('ethernet:notification-clicked', handler);
      return () => window.removeEventListener('ethernet:notification-clicked', handler);
    },
    notificationsDisabledGet: () => invoke('notifications_disabled_get'),
    notificationsDisabledSet: (disabled) => invoke('notifications_disabled_set', { disabled }),
    onNotificationsDisabledChange: (cb) => {
      const handler = (e) => cb(e.detail);
      window.addEventListener('ethernet:notifications-disabled-changed', handler);
      return () => window.removeEventListener('ethernet:notifications-disabled-changed', handler);
    },
    nativeNotificationsGet: () => invoke('native_notifications_get'),
    nativeNotificationsSet: (enabled) => invoke('native_notifications_set', { enabled }),

    // --- Закрытие в трей ---
    closeToTrayDisabledGet: () => invoke('close_to_tray_disabled_get'),
    closeToTrayDisabledSet: (disabled) => invoke('close_to_tray_disabled_set', { disabled }),

    // --- Безопасный режим ---
    safeModeGet: () => invoke('safe_mode_get'),
    safeModeSet: (enabled) => invoke('safe_mode_set', { enabled }),
    lastCrashedPluginGet: () => invoke('last_crashed_plugin_get'),
    clearLastCrashedPlugin: () => invoke('clear_last_crashed_plugin'),
    reportPluginCrash: (pluginId, error) => invoke('report_plugin_crash', { pluginId, error }),

    // --- Счетчик непрочитанных ---
    setUnreadCount: (count) => invoke('set_unread_count', { count }),

    // --- Очистка памяти и сборка мусора ---
    trimMemory: () => {
      if (typeof window.__ethernetPurgeMediaCache === 'function') {
        try { window.__ethernetPurgeMediaCache(); } catch {}
      }
      if (typeof window.gc === 'function') {
        try { window.gc(); } catch {}
      }
      return invoke('trim_memory');
    },
    getProcessMemoryStats: () => invoke('get_process_memory_stats'),

    // --- Локальный переводчик (Bergamot / WebView2) ---
    translatorGetSettings: () => invoke('translator_get_settings'),
    translatorSetSettings: (settings) => invoke('translator_set_settings', { settings }),
    translatorGetCatalog: (forceRefresh) => invoke('translator_get_catalog', { forceRefresh: Boolean(forceRefresh) }),
    translatorListInstalled: () => invoke('translator_list_installed'),
    translatorDownloadPair: (pair) => invoke('translator_download_pair', { pair }),
    translatorDeletePair: (pair) => invoke('translator_delete_pair', { pair }),
    translatorClearAll: () => invoke('translator_clear_all'),
    onTranslatorDownloadProgress: (cb) => {
      const handler = (e) => cb(e.detail);
      window.addEventListener('ethernet:translator-download-progress', handler);
      return () => window.removeEventListener('ethernet:translator-download-progress', handler);
    },

    // --- Локальная расшифровка голосовых и видеокружков (Whisper ONNX) ---
    transcriberGetSettings: () => invoke('transcriber_get_settings'),
    transcriberSetSettings: (settings) => invoke('transcriber_set_settings', { settings }),
    transcriberListModels: () => invoke('transcriber_list_models'),
    transcriberDownloadModel: (model) => invoke('transcriber_download_model', { model }),
    transcriberDeleteModel: (model) => invoke('transcriber_delete_model', { model }),
    transcriberClearAll: () => invoke('transcriber_clear_all'),
    onTranscriberDownloadProgress: (cb) => {
      const handler = (e) => cb(e.detail);
      window.addEventListener('ethernet:transcriber-download-progress', handler);
      return () => window.removeEventListener('ethernet:transcriber-download-progress', handler);
    },

    // --- Энергосбережение ---
    onPowerSuspend: (cb) => {
      window.addEventListener('hermes:power-suspend', cb);
      return () => window.removeEventListener('hermes:power-suspend', cb);
    },
    onPowerResume: (cb) => {
      window.addEventListener('hermes:power-resume', cb);
      return () => window.removeEventListener('hermes:power-resume', cb);
    },
  };

  Object.freeze(desktopBridge);
  for (const prop of ['ethernetDesktop', 'hermesDesktop', 'desktopBridge']) {
    try {
      Object.defineProperty(window, prop, {
        value: desktopBridge,
        writable: false,
        configurable: false,
        enumerable: true,
      });
    } catch {
      window[prop] = desktopBridge;
    }
  }

  // Умный менеджер памяти:
  // 1. Очистка JS-кучи через window.gc() при необходимости
  // 2. Сброс физической памяти ОС (trim_memory / EmptyWorkingSet) при навигации, смене чата, idle (15с) и blur
  let lastUserActivity = Date.now();
  let isWindowFocused = typeof document.hasFocus === 'function' ? document.hasFocus() : true;
  let idleTrimmed = false;
  let navCleanupTimer = null;
  let navFollowupTimer = null;

  const runMemoryCleanup = (purgeMedia) => {
    if (purgeMedia && typeof window.__ethernetPurgeMediaCache === 'function') {
      try { window.__ethernetPurgeMediaCache(); } catch {}
    }
    if (typeof window.gc === 'function') {
      try { window.gc(); } catch {}
    }
    invoke('trim_memory');
  };

  const markActivity = () => {
    lastUserActivity = Date.now();
    idleTrimmed = false;
  };

  ['mousemove', 'mousedown', 'keydown', 'wheel', 'touchstart', 'scroll'].forEach((evt) => {
    window.addEventListener(evt, markActivity, { passive: true, capture: true });
  });

  window.addEventListener('focus', () => {
    isWindowFocused = true;
    lastUserActivity = Date.now();
    idleTrimmed = false;
  });

  window.addEventListener('blur', () => {
    isWindowFocused = false;
    // Когда окно свернуто или потеряло фокус — сбрасываем кэш и память через 1500 мс
    setTimeout(() => {
      if (!isWindowFocused) {
        runMemoryCleanup(true);
      }
    }, 1500);
  });

  // При навигации (переключение чата, выход из настроек, свайп папок)
  // Дебаунс очистки неактивных медиа-кэшей, JS-кучи и рабочего набора
  const triggerNavigationCleanup = () => {
    if (navCleanupTimer) clearTimeout(navCleanupTimer);
    if (navFollowupTimer) clearTimeout(navFollowupTimer);
    navCleanupTimer = setTimeout(() => {
      navCleanupTimer = null;
      runMemoryCleanup(true);
    }, 300);
    navFollowupTimer = setTimeout(() => {
      navFollowupTimer = null;
      runMemoryCleanup(true);
    }, 900);
  };

  window.addEventListener('popstate', triggerNavigationCleanup);
  window.addEventListener('hashchange', triggerNavigationCleanup);
  window.addEventListener('ethernet:navigate', triggerNavigationCleanup);

  // Перехват внутренних pushState / replaceState Telegram Web Teact-роутера
  try {
    const origPushState = history.pushState;
    if (origPushState) {
      history.pushState = function(...args) {
        const ret = origPushState.apply(this, args);
        window.dispatchEvent(new Event('ethernet:navigate'));
        return ret;
      };
    }
    const origReplaceState = history.replaceState;
    if (origReplaceState) {
      history.replaceState = function(...args) {
        const ret = origReplaceState.apply(this, args);
        window.dispatchEvent(new Event('ethernet:navigate'));
        return ret;
      };
    }
  } catch {}

  // Фоновая проверка простоя (idle):
  // Если пользователь не взаимодействует >= 30 секунд — однократно сбрасываем кэши и рабочий набор
  setInterval(() => {
    const idleSeconds = (Date.now() - lastUserActivity) / 1000;
    if (!idleTrimmed && idleSeconds >= 30) {
      idleTrimmed = true;
      runMemoryCleanup(true);
    }
  }, 10000);

  // Очистка рабочего набора при воспроизведении аудио / медиа
  document.addEventListener('play', (e) => {
    if (e.target && (e.target.tagName === 'AUDIO' || e.target.tagName === 'VIDEO')) {
      setTimeout(() => {
        runMemoryCleanup(false);
      }, 2000);
    }
  }, true);

  console.log('[ethernet-tauri] Desktop Bridge v2 with active chat & idle memory manager initialized');

  // Подписка на нативные события Tauri (клик по уведомлению, тумблер звука в трее, размер окна)
  (function bindTauriEvents() {
    let attempts = 0;
    const tryBind = () => {
      const ev = window.__TAURI__ && window.__TAURI__.event;
      if (ev && typeof ev.listen === 'function') {
        ev.listen('ethernet:notification-clicked', (e) => {
          window.dispatchEvent(new CustomEvent('ethernet:notification-clicked', { detail: e.payload }));
        }).catch(() => {});
        ev.listen('ethernet:notifications-disabled-changed', (e) => {
          window.dispatchEvent(new CustomEvent('ethernet:notifications-disabled-changed', { detail: e.payload }));
        }).catch(() => {});
        ev.listen('ethernet:window-maximized-changed', (e) => {
          document.documentElement.classList.toggle('is-window-maximized', Boolean(e.payload));
          window.dispatchEvent(new CustomEvent('ethernet:window-maximized-changed', { detail: e.payload }));
        }).catch(() => {});
        ev.listen('ethernet:fullscreen-changed', (e) => {
          document.documentElement.classList.toggle('is-fullscreen', Boolean(e.payload));
        }).catch(() => {});
        ev.listen('ethernet:translator-download-progress', (e) => {
          window.dispatchEvent(new CustomEvent('ethernet:translator-download-progress', { detail: e.payload }));
        }).catch(() => {});
        ev.listen('ethernet:transcriber-download-progress', (e) => {
          window.dispatchEvent(new CustomEvent('ethernet:transcriber-download-progress', { detail: e.payload }));
        }).catch(() => {});
        return;
      }
      if (++attempts < 40) {
        setTimeout(tryBind, 100);
      }
    };
    tryBind();
  })();
})();
