export type TranslatorProvider = 'auto' | 'bergamot' | 'webview2' | 'telegram';

export interface EthernetTranslatorSettings {
  enabled: boolean;
  provider: TranslatorProvider;
  idleUnloadMinutes: number;
  translateMessages: boolean;
  translateChats: boolean;
  sourceLanguage: string;
  targetLanguage: string;
}

const STORAGE_KEY = 'ethernet_translator_settings_v1';

const DEFAULT_SETTINGS: EthernetTranslatorSettings = {
  enabled: true,
  provider: 'auto',
  idleUnloadMinutes: 2.5,
  translateMessages: true,
  translateChats: true,
  sourceLanguage: 'auto',
  targetLanguage: '',
};

let currentSettings: EthernetTranslatorSettings = loadFromLocalStorage();
let isHydratedFromDesktop = false;
const listeners = new Set<(settings: EthernetTranslatorSettings) => void>();

function normalizeLanguageValue(raw: unknown, allowAuto: boolean): string {
  if (typeof raw !== 'string') return allowAuto ? 'auto' : '';
  const clean = raw.trim().toLowerCase().replace(/-/g, '_');
  if (!clean) return allowAuto ? 'auto' : '';
  if (clean === 'auto') return allowAuto ? 'auto' : '';
  if (/^[a-z]{2,3}(_[a-z]{2,4})?$/.test(clean)) return clean;
  return allowAuto ? 'auto' : '';
}

function normalizeSettings(raw: Partial<EthernetTranslatorSettings> | undefined | null): EthernetTranslatorSettings {
  const provider = raw?.provider;
  const validProvider: TranslatorProvider = (
    provider === 'auto' || provider === 'bergamot' || provider === 'webview2' || provider === 'telegram'
  ) ? provider : DEFAULT_SETTINGS.provider;

  const rawMinutes = Number(raw?.idleUnloadMinutes);
  const idleUnloadMinutes = Number.isFinite(rawMinutes)
    ? Math.min(60, Math.max(0.5, rawMinutes))
    : DEFAULT_SETTINGS.idleUnloadMinutes;

  return {
    enabled: raw?.enabled !== undefined ? Boolean(raw.enabled) : DEFAULT_SETTINGS.enabled,
    provider: validProvider,
    idleUnloadMinutes,
    translateMessages: raw?.translateMessages !== undefined
      ? Boolean(raw.translateMessages)
      : DEFAULT_SETTINGS.translateMessages,
    translateChats: raw?.translateChats !== undefined
      ? Boolean(raw.translateChats)
      : DEFAULT_SETTINGS.translateChats,
    sourceLanguage: normalizeLanguageValue(raw?.sourceLanguage, true),
    targetLanguage: normalizeLanguageValue(raw?.targetLanguage, false),
  };
}

function loadFromLocalStorage(): EthernetTranslatorSettings {
  try {
    if (typeof localStorage === 'undefined') return { ...DEFAULT_SETTINGS };
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_SETTINGS };
    return normalizeSettings(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

function saveToLocalStorage(settings: EthernetTranslatorSettings) {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    }
  } catch {
    // ignore storage quota errors
  }
}

function notifyListeners() {
  const snapshot = { ...currentSettings };
  listeners.forEach((cb) => {
    try {
      cb(snapshot);
    } catch {
      // ignore subscriber errors
    }
  });
}

export function getTranslatorSettings(): EthernetTranslatorSettings {
  if (!isHydratedFromDesktop) {
    void hydrateTranslatorSettingsFromDesktop();
  }
  return { ...currentSettings };
}

export async function hydrateTranslatorSettingsFromDesktop(): Promise<EthernetTranslatorSettings> {
  if (isHydratedFromDesktop) {
    return { ...currentSettings };
  }
  isHydratedFromDesktop = true;
  try {
    const api = typeof window !== 'undefined' ? (window.ethernetDesktop || window.hermesDesktop) : undefined;
    if (api?.translatorGetSettings) {
      const desktopSettings = await api.translatorGetSettings();
      if (desktopSettings && typeof desktopSettings === 'object') {
        currentSettings = normalizeSettings(desktopSettings as Partial<EthernetTranslatorSettings>);
        saveToLocalStorage(currentSettings);
        notifyListeners();
      }
    }
  } catch {
    // keep localStorage settings
  }
  return { ...currentSettings };
}

export async function updateTranslatorSettings(
  patch: Partial<EthernetTranslatorSettings>,
): Promise<EthernetTranslatorSettings> {
  const next = normalizeSettings({
    ...currentSettings,
    ...patch,
  });
  currentSettings = next;
  saveToLocalStorage(next);
  notifyListeners();

  try {
    const api = typeof window !== 'undefined' ? (window.ethernetDesktop || window.hermesDesktop) : undefined;
    if (api?.translatorSetSettings) {
      const saved = await api.translatorSetSettings(next);
      if (saved && typeof saved === 'object') {
        currentSettings = normalizeSettings(saved as Partial<EthernetTranslatorSettings>);
        saveToLocalStorage(currentSettings);
        notifyListeners();
      }
    }
  } catch {
    // already persisted locally
  }

  return { ...currentSettings };
}

export function subscribeTranslatorSettings(
  cb: (settings: EthernetTranslatorSettings) => void,
): () => void {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function isLocalTranslatorActive(): boolean {
  const s = getTranslatorSettings();
  return s.enabled && s.provider !== 'telegram';
}

export function isWebView2TranslatorApiSupported(): boolean {
  if (typeof window === 'undefined') return false;
  const translatorGlobal = (window as { Translator?: { availability?: unknown; create?: unknown } }).Translator;
  return Boolean(
    translatorGlobal
    && typeof translatorGlobal.availability === 'function'
    && typeof translatorGlobal.create === 'function',
  );
}

export async function probeWebView2TranslatorAvailability(
  sourceLang = 'en',
  targetLang = 'ru',
): Promise<boolean> {
  if (!isWebView2TranslatorApiSupported()) return false;
  const translatorGlobal = (window as unknown as {
    Translator?: { availability?: (opts: { sourceLanguage: string; targetLanguage: string }) => Promise<string> };
  }).Translator;
  if (!translatorGlobal?.availability) return false;

  const bcpSrc = sourceLang === 'zh_hant' ? 'zh-Hant' : (sourceLang === 'auto' ? 'en' : sourceLang);
  const bcpDst = targetLang === 'zh_hant' ? 'zh-Hant' : (targetLang || 'ru');
  const pairSrc = bcpSrc === bcpDst ? (bcpDst === 'en' ? 'ru' : 'en') : bcpSrc;

  try {
    const res = await translatorGlobal.availability({
      sourceLanguage: pairSrc,
      targetLanguage: bcpDst,
    });
    return res === 'available' || res === 'downloadable' || res === 'downloading';
  } catch {
    return false;
  }
}
