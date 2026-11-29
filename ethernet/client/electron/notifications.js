const container = document.getElementById('container');
const activeCards = new Map();
const NOTIF_TIMEOUT = 5000;

function getGradient(title) {
  const gradients = [
    'linear-gradient(135deg, #e53935, #e35d5b)',
    'linear-gradient(135deg, #d81b60, #ba68c8)',
    'linear-gradient(135deg, #8e24aa, #ab47bc)',
    'linear-gradient(135deg, #5e35b1, #7e57c2)',
    'linear-gradient(135deg, #3949ab, #5c6bc0)',
    'linear-gradient(135deg, #1e88e5, #42a5f5)',
    'linear-gradient(135deg, #00897b, #26a69a)',
    'linear-gradient(135deg, #43a047, #66bb6a)',
    'linear-gradient(135deg, #fb8c00, #ffa726)',
    'linear-gradient(135deg, #f4511e, #ff7043)',
  ];
  let hash = 0;
  for (let i = 0; i < (title || '').length; i++) {
    hash = (hash << 5) - hash + title.charCodeAt(i);
    hash |= 0;
  }
  return gradients[Math.abs(hash) % gradients.length];
}

function removeCard(id) {
  const cardData = activeCards.get(id);
  if (!cardData) return;

  if (cardData.timer) clearTimeout(cardData.timer);
  cardData.element.classList.add('leaving');

  setTimeout(() => {
    if (cardData.element.parentNode) {
      cardData.element.parentNode.removeChild(cardData.element);
    }
    activeCards.delete(id);
    updateContainerState();
    if (window.notifBridge) {
      window.notifBridge.dismissNotification(id);
    }
  }, 240);
}

let lastReportedHeight = -1;

function updateContainerState() {
  const count = activeCards.size;
  const height = count === 0 ? 0 : Math.min(count * 86 + 20, 360);
  if (height === lastReportedHeight) return;
  lastReportedHeight = height;
  if (window.notifBridge) {
    window.notifBridge.setHeight(height);
  }
}

function isSafeIconUrl(url) {
  if (!url || typeof url !== 'string') return false;
  const trimmed = url.trim();
  return /^(data:image\/(png|jpeg|jpg|webp|gif);base64,|blob:|app:\/\/localhost\/|http:\/\/app\.localhost\/)/i.test(trimmed);
}

function addNotification(data) {
  const { id = String(Date.now()), title = '', body = '', icon = '', time = '', chatId, messageId } = data;
  if (activeCards.has(id)) return;

  // Keep maximum 3 stacked notifications
  if (activeCards.size >= 3) {
    const oldestId = activeCards.keys().next().value;
    removeCard(oldestId);
  }

  const card = document.createElement('div');
  card.className = 'notif-card';

  // Avatar
  const avatar = document.createElement('div');
  avatar.className = 'notif-avatar';
  if (isSafeIconUrl(icon)) {
    const img = document.createElement('img');
    img.src = icon.trim();
    img.onerror = () => {
      img.remove();
      avatar.style.background = getGradient(title);
      avatar.textContent = (title.trim()[0] || '').toUpperCase();
    };
    avatar.appendChild(img);
  } else {
    avatar.style.background = getGradient(title);
    avatar.textContent = (title.trim()[0] || '').toUpperCase();
  }

  // Content
  const content = document.createElement('div');
  content.className = 'notif-content';

  const header = document.createElement('div');
  header.className = 'notif-header';

  const titleEl = document.createElement('div');
  titleEl.className = 'notif-title';
  titleEl.textContent = title;

  const timeEl = document.createElement('div');
  timeEl.className = 'notif-time';
  timeEl.textContent = time || new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

  header.appendChild(titleEl);
  header.appendChild(timeEl);

  const bodyEl = document.createElement('div');
  bodyEl.className = 'notif-body';
  bodyEl.textContent = body;

  content.appendChild(header);
  content.appendChild(bodyEl);

  // Close Button
  const closeBtn = document.createElement('div');
  closeBtn.className = 'notif-close';
  closeBtn.textContent = '✕';
  closeBtn.onclick = (e) => {
    e.stopPropagation();
    removeCard(id);
  };

  card.appendChild(avatar);
  card.appendChild(content);
  card.appendChild(closeBtn);

  // Click on card
  card.onclick = () => {
    if (window.notifBridge) {
      window.notifBridge.clickNotification({ chatId, messageId });
    }
    removeCard(id);
  };

  // Mouse events
  let dismissTimer = setTimeout(() => {
    removeCard(id);
  }, NOTIF_TIMEOUT);

  card.onmouseenter = () => {
    if (dismissTimer) clearTimeout(dismissTimer);
  };

  card.onmouseleave = () => {
    dismissTimer = setTimeout(() => {
      removeCard(id);
    }, 2500);
  };

  container.appendChild(card);
  activeCards.set(id, { element: card, timer: dismissTimer });
  updateContainerState();
}

if (window.notifBridge) {
  window.notifBridge.onAddNotification((data) => {
    addNotification(data);
  });
} else {
  const invokeFn = (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function')
    ? (cmd, args) => window.__TAURI__.core.invoke(cmd, args)
    : (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function')
      ? (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args)
      : null;
  const tEvent = window.__TAURI__ && window.__TAURI__.event;
  if (invokeFn) {
    let onAddCb = () => {};
    window.notifBridge = {
      clickNotification: (data) => invokeFn('notif_clicked', { data }).catch(() => {}),
      dismissNotification: () => {},
      setIgnoreMouse: (ignore) => invokeFn('notif_ignore_mouse', { ignore: Boolean(ignore) }).catch(() => {}),
      setHeight: (height) => invokeFn('notif_set_height', { height: Number(height) || 0 }).catch(() => {}),
      onAddNotification: (cb) => {
        onAddCb = cb;
      },
    };
    window.notifBridge.onAddNotification((data) => addNotification(data));

    let isDraining = false;
    window.__ethDrainNotifs = async () => {
      if (isDraining) return;
      isDraining = true;
      try {
        const pending = await invokeFn('notif_ready');
        if (Array.isArray(pending)) {
          pending.forEach((item) => addNotification(item));
        }
      } catch {} finally {
        isDraining = false;
      }
    };

    (async () => {
      try {
        if (tEvent && typeof tEvent.listen === 'function') {
          await tEvent.listen('ethernet:notif-drain', () => {
            window.__ethDrainNotifs();
          });
          await tEvent.listen('ethernet:notif-add', (ev) => {
            if (ev && ev.payload) {
              onAddCb(ev.payload);
            } else {
              window.__ethDrainNotifs();
            }
          });
        }
      } catch {}
      await window.__ethDrainNotifs();
      setTimeout(() => {
        if (window.__ethDrainNotifs) window.__ethDrainNotifs();
      }, 250);
    })();
  }
}
