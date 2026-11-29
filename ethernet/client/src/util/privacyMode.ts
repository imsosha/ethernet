export type PrivacyEffectMode = 'blur' | 'ransom';

export type PrivacyTargets = {
  avatars: boolean;
  chatNames: boolean;
  messagePreviews: boolean;
  media: boolean;
  phoneNumbers: boolean;
  usernames: boolean;
  linkedChannels: boolean;
  bio: boolean;
};

export type PrivacySettings = {
  enabled: boolean;
  mode: PrivacyEffectMode;
  revealOnHover: boolean;
  targets: PrivacyTargets;
};

export const DEFAULT_PRIVACY_TARGETS: PrivacyTargets = {
  avatars: true,
  chatNames: true,
  messagePreviews: true,
  media: true,
  phoneNumbers: true,
  usernames: true,
  linkedChannels: true,
  bio: true,
};

export const DEFAULT_PRIVACY_SETTINGS: PrivacySettings = {
  enabled: false,
  mode: 'blur',
  revealOnHover: true,
  targets: { ...DEFAULT_PRIVACY_TARGETS },
};

const STORAGE_KEY = 'ethernet_privacy_mode';
const RANSOM_CHARS = ['e', 't', 'h', '4', '!', '#', 'n', '$'];
const RANSOM_TICK_MS = 480;

const listeners = new Set<(settings: PrivacySettings) => void>();
const scrambleStates = new WeakMap<HTMLElement, { chars: string[]; cursor: number }>();

let currentPrivacySettings: PrivacySettings = loadPrivacySettings();
let ransomIntervalId: number | undefined;
let ransomObserver: MutationObserver | undefined;
let mutationRefreshScheduled = false;

function normalizePrivacySettings(raw: Partial<PrivacySettings> | undefined): PrivacySettings {
  const rawTargets = raw?.targets || ({} as Partial<PrivacyTargets>);
  const pick = (k: keyof PrivacyTargets) => (
    rawTargets[k] !== undefined ? Boolean(rawTargets[k]) : DEFAULT_PRIVACY_TARGETS[k]
  );

  return {
    enabled: Boolean(raw?.enabled),
    mode: raw?.mode === 'ransom' ? 'ransom' : 'blur',
    revealOnHover: raw?.revealOnHover !== undefined ? Boolean(raw.revealOnHover) : true,
    targets: {
      avatars: pick('avatars'),
      chatNames: pick('chatNames'),
      messagePreviews: pick('messagePreviews'),
      media: pick('media'),
      phoneNumbers: pick('phoneNumbers'),
      usernames: pick('usernames'),
      linkedChannels: pick('linkedChannels'),
      bio: pick('bio'),
    },
  };
}

function loadPrivacySettings(): PrivacySettings {
  try {
    if (typeof localStorage !== 'undefined') {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        return normalizePrivacySettings(JSON.parse(raw));
      }
    }
  } catch {}
  return normalizePrivacySettings(undefined);
}

function randomRansomChar(): string {
  return RANSOM_CHARS[Math.floor(Math.random() * RANSOM_CHARS.length)];
}

function makeRansomBuffer(len: number): string[] {
  const out: string[] = [];
  for (let i = 0; i < len; i++) {
    out.push(randomRansomChar());
  }
  return out;
}

function getActiveRansomGroups(t: PrivacyTargets): { selector: string; minLen: number; maxLen: number; isMedia?: boolean }[] {
  const groups: { selector: string; minLen: number; maxLen: number; isMedia?: boolean }[] = [];
  // Container targets first so nested inline entities (e.g., links inside Bio) never double-scramble
  if (t.bio) {
    groups.push({
      selector: '[data-privacy-target="bio"]',
      minLen: 16,
      maxLen: 36,
    });
  }
  if (t.linkedChannels) {
    groups.push({
      selector: [
        '[data-privacy-target="linkedChannel"] .fullName',
        '[data-privacy-target="linkedChannel"] .last-message',
        '[data-privacy-target="linkedChannel"] [class*="personalChannelSubscribers"]',
      ].join(', '),
      minLen: 8,
      maxLen: 20,
    });
  }
  if (t.chatNames) {
    groups.push({
      selector: [
        '.Chat .fullName',
        '.MiddleHeader .ChatInfo .fullName',
        '.MiddleHeader .ChatInfo .status',
        '.Message .message-title-name',
        '.Message .sender-title',
        '#RightColumn .fullName',
        '.ProfileInfo .fullName',
        '.ProfileInfo .title',
        '.ProfileInfo .status',
      ].join(', '),
      minLen: 6,
      maxLen: 16,
    });
  }
  if (t.messagePreviews) {
    groups.push({
      selector: '.Chat .last-message, .Chat .LastMessageMeta',
      minLen: 8,
      maxLen: 22,
    });
  }
  if (t.phoneNumbers) {
    groups.push({
      selector: '[data-privacy-target="phone"], [data-entity-type="MessageEntityPhone"], a[href^="tel:"]',
      minLen: 10,
      maxLen: 14,
    });
  }
  if (t.usernames) {
    groups.push({
      selector: '[data-privacy-target="username"], a.text-entity-link.username-link, a[data-entity-type="MessageEntityMention"]',
      minLen: 6,
      maxLen: 15,
    });
  }
  if (t.avatars) {
    groups.push({
      selector: [
        '.Chat .Avatar',
        '.MiddleHeader .Avatar',
        '.Message > .Avatar',
        '#RightColumn .Avatar',
        '.ProfileInfo .Avatar',
      ].join(', '),
      minLen: 4,
      maxLen: 6,
      isMedia: true,
    });
  }
  if (t.media) {
    groups.push({
      selector: '.Message .media-inner, .Message .Album, .Message .StickerView, .Message .Voice, .Message .VideoPlayer, .Message .RoundVideo',
      minLen: 6,
      maxLen: 8,
      isMedia: true,
    });
  }
  if (t.linkedChannels) {
    groups.push({
      selector: '[data-privacy-target="linkedChannel"] .Avatar',
      minLen: 4,
      maxLen: 6,
      isMedia: true,
    });
  }
  return groups;
}

function clearAllScrambleAttributes() {
  if (typeof document === 'undefined') return;
  document.querySelectorAll('[data-privacy-scramble]').forEach((el) => {
    el.removeAttribute('data-privacy-scramble');
  });
}

function tickRansomCarousel(advance = true) {
  if (typeof document === 'undefined' || document.hidden) return;
  if (!currentPrivacySettings.enabled || currentPrivacySettings.mode !== 'ransom') return;

  const groups = getActiveRansomGroups(currentPrivacySettings.targets);
  const activeNodes = new Set<Element>();

  groups.forEach((group) => {
    const nodes = document.querySelectorAll(group.selector);
    nodes.forEach((node) => {
      if (!(node instanceof HTMLElement) || !node.isConnected) return;
      if (node.offsetWidth === 0 && node.offsetHeight === 0) return;
      // Avoid double-scrambling child nodes inside an already-scrambled parent (e.g., Bio links)
      const parentScramble = node.parentElement?.closest('[data-privacy-scramble]');
      if (parentScramble && activeNodes.has(parentScramble)) return;

      activeNodes.add(node);
      let entry = scrambleStates.get(node);
      if (!entry) {
        const rawLen = group.isMedia
          ? group.minLen
          : (node.textContent || '').trim().length || group.minLen;
        const clampedLen = Math.max(group.minLen, Math.min(group.maxLen, rawLen));
        entry = {
          chars: makeRansomBuffer(clampedLen),
          cursor: Math.floor(Math.random() * clampedLen),
        };
        scrambleStates.set(node, entry);
      } else if (advance && entry.chars.length > 0) {
        // Smooth sequential update: mutate 1 character per tick
        const idx = entry.cursor % entry.chars.length;
        const curr = entry.chars[idx];
        const charIdx = RANSOM_CHARS.indexOf(curr);
        entry.chars[idx] = RANSOM_CHARS[(charIdx + 1) % RANSOM_CHARS.length];
        entry.cursor = (idx + 1) % entry.chars.length;
      }

      const value = entry.chars.join('');
      if (node.getAttribute('data-privacy-scramble') !== value) {
        node.setAttribute('data-privacy-scramble', value);
      }
    });
  });

  document.querySelectorAll('[data-privacy-scramble]').forEach((el) => {
    if (!activeNodes.has(el)) {
      el.removeAttribute('data-privacy-scramble');
    }
  });
}

function syncRansomEngine() {
  if (typeof window === 'undefined' || typeof document === 'undefined') return;
  const shouldRun = currentPrivacySettings.enabled && currentPrivacySettings.mode === 'ransom';

  if (!shouldRun) {
    if (ransomIntervalId !== undefined) {
      window.clearInterval(ransomIntervalId);
      ransomIntervalId = undefined;
    }
    if (ransomObserver) {
      ransomObserver.disconnect();
      ransomObserver = undefined;
    }
    clearAllScrambleAttributes();
    return;
  }

  tickRansomCarousel(false);

  if (ransomIntervalId === undefined) {
    ransomIntervalId = window.setInterval(() => {
      tickRansomCarousel(true);
    }, RANSOM_TICK_MS);
  }

  if (!ransomObserver && document.body) {
    ransomObserver = new MutationObserver(() => {
      if (mutationRefreshScheduled) return;
      mutationRefreshScheduled = true;
      window.requestAnimationFrame(() => {
        mutationRefreshScheduled = false;
        tickRansomCarousel(false);
      });
    });
    ransomObserver.observe(document.body, { childList: true, subtree: true });
  }
}

export function applyPrivacyDomAttributes(settings: PrivacySettings) {
  if (typeof document === 'undefined' || !document.documentElement) return;
  const { dataset } = document.documentElement;

  if (settings.enabled) {
    dataset.privacyEnabled = 'true';
  } else {
    delete dataset.privacyEnabled;
  }

  dataset.privacyMode = settings.mode;
  dataset.privacyReveal = settings.revealOnHover ? 'true' : 'false';

  const setTargetAttr = (attrKey: string, enabled: boolean) => {
    if (enabled) {
      dataset[attrKey] = 'true';
    } else {
      delete dataset[attrKey];
    }
  };

  setTargetAttr('privacyAvatars', settings.targets.avatars);
  setTargetAttr('privacyNames', settings.targets.chatNames);
  setTargetAttr('privacyPreviews', settings.targets.messagePreviews);
  setTargetAttr('privacyMedia', settings.targets.media);
  setTargetAttr('privacyPhones', settings.targets.phoneNumbers);
  setTargetAttr('privacyUsernames', settings.targets.usernames);
  setTargetAttr('privacyChannels', settings.targets.linkedChannels);
  setTargetAttr('privacyBio', settings.targets.bio);

  syncRansomEngine();
}

export function getPrivacySettings(): PrivacySettings {
  return currentPrivacySettings;
}

export function savePrivacySettings(next: PrivacySettings) {
  currentPrivacySettings = normalizePrivacySettings(next);
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(currentPrivacySettings));
    }
  } catch {}

  applyPrivacyDomAttributes(currentPrivacySettings);

  listeners.forEach((listener) => {
    try {
      listener(currentPrivacySettings);
    } catch {}
  });
}

export function togglePrivacyMode(): PrivacySettings {
  const next: PrivacySettings = {
    ...currentPrivacySettings,
    enabled: !currentPrivacySettings.enabled,
  };
  savePrivacySettings(next);
  return next;
}

export function subscribePrivacySettings(listener: (settings: PrivacySettings) => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

if (typeof window !== 'undefined') {
  const start = () => applyPrivacyDomAttributes(currentPrivacySettings);
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', start, { once: true });
  } else {
    start();
  }

  document.addEventListener('visibilitychange', () => {
    if (!document.hidden && currentPrivacySettings.enabled && currentPrivacySettings.mode === 'ransom') {
      tickRansomCarousel(false);
    }
  });

  window.addEventListener('keydown', (event: KeyboardEvent) => {
    if (event.repeat || event.isComposing) return;
    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && event.code === 'KeyP') {
      event.preventDefault();
      togglePrivacyMode();
    }
  });
}
