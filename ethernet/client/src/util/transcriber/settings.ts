export type WhisperModelId = 'whisper-tiny' | 'whisper-base' | 'whisper-small';

export interface EthernetTranscriberSettings {
  enabled: boolean;
  model: WhisperModelId;
  language: string;
  idleUnloadMinutes: number;
}

const STORAGE_KEY = 'ethernet_transcriber_settings_v1';

const DEFAULT_SETTINGS: EthernetTranscriberSettings = {
  enabled: true,
  model: 'whisper-base',
  language: 'auto',
  idleUnloadMinutes: 2.5,
};

let currentSettings: EthernetTranscriberSettings = loadFromLocalStorage();
let isHydratedFromDesktop = false;
const listeners = new Set<(settings: EthernetTranscriberSettings) => void>();

function normalizeModelId(raw: unknown): WhisperModelId {
  if (raw === 'whisper-tiny' || raw === 'whisper-base' || raw === 'whisper-small') {
    return raw;
  }
  return DEFAULT_SETTINGS.model;
}

function normalizeLanguageValue(raw: unknown): string {
  if (typeof raw !== 'string') return DEFAULT_SETTINGS.language;
  const clean = raw.trim().toLowerCase();
  if (!clean || clean === 'auto') return 'auto';
  if (/^[a-z]{2,24}$/.test(clean)) return clean;
  return 'auto';
}

function normalizeSettings(raw: Partial<EthernetTranscriberSettings> | undefined | null): EthernetTranscriberSettings {
  const rawMinutes = Number(raw?.idleUnloadMinutes);
  const idleUnloadMinutes = Number.isFinite(rawMinutes)
    ? Math.min(60, Math.max(0.5, rawMinutes))
    : DEFAULT_SETTINGS.idleUnloadMinutes;

  return {
    enabled: raw?.enabled !== undefined ? Boolean(raw.enabled) : DEFAULT_SETTINGS.enabled,
    model: normalizeModelId(raw?.model),
    language: normalizeLanguageValue(raw?.language),
    idleUnloadMinutes,
  };
}

function loadFromLocalStorage(): EthernetTranscriberSettings {
  try {
    if (typeof localStorage === 'undefined') return { ...DEFAULT_SETTINGS };
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_SETTINGS };
    return normalizeSettings(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

function saveToLocalStorage(settings: EthernetTranscriberSettings) {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    }
  } catch {
    // ignore storage errors
  }
}

function notifyListeners() {
  const snapshot = { ...currentSettings };
  listeners.forEach((cb) => {
    try { cb(snapshot); } catch {}
  });
}

export function getTranscriberSettings(): EthernetTranscriberSettings {
  if (!isHydratedFromDesktop) {
    void hydrateTranscriberSettingsFromDesktop();
  }
  return { ...currentSettings };
}

export async function hydrateTranscriberSettingsFromDesktop(): Promise<EthernetTranscriberSettings> {
  if (isHydratedFromDesktop) {
    return { ...currentSettings };
  }
  isHydratedFromDesktop = true;
  try {
    const api = typeof window !== 'undefined' ? (window.ethernetDesktop || window.hermesDesktop) : undefined;
    if (api?.transcriberGetSettings) {
      const desktopSettings = await api.transcriberGetSettings();
      if (desktopSettings && typeof desktopSettings === 'object') {
        currentSettings = normalizeSettings(desktopSettings as Partial<EthernetTranscriberSettings>);
        saveToLocalStorage(currentSettings);
        notifyListeners();
      }
    }
  } catch {
    // keep localStorage settings
  }
  return { ...currentSettings };
}

export async function updateTranscriberSettings(
  patch: Partial<EthernetTranscriberSettings>,
): Promise<EthernetTranscriberSettings> {
  const next = normalizeSettings({
    ...currentSettings,
    ...patch,
  });
  currentSettings = next;
  saveToLocalStorage(next);
  notifyListeners();

  try {
    const api = typeof window !== 'undefined' ? (window.ethernetDesktop || window.hermesDesktop) : undefined;
    if (api?.transcriberSetSettings) {
      const saved = await api.transcriberSetSettings(next);
      if (saved && typeof saved === 'object') {
        currentSettings = normalizeSettings(saved as Partial<EthernetTranscriberSettings>);
        saveToLocalStorage(currentSettings);
        notifyListeners();
      }
    }
  } catch {
    // already persisted locally
  }

  return { ...currentSettings };
}

export function subscribeTranscriberSettings(
  cb: (settings: EthernetTranscriberSettings) => void,
): () => void {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function isLocalTranscriptionActive(): boolean {
  return getTranscriberSettings().enabled;
}
