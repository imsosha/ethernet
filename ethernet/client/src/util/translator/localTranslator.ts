import type { ApiFormattedText } from '../../api/types';
import { getActions } from '../../global';

import { getEthernetString } from '../ethernetLang';
import { detectLanguage } from '../languageDetection';
import { getTranslationFn } from '../localization';
import LimitedMap from '../primitives/LimitedMap';
import {
  extractProtectedText,
  type ProtectedExtraction,
  restoreProtectedText,
} from './formatting';
import {
  getTranslatorSettings,
  isWebView2TranslatorApiSupported,
  probeWebView2TranslatorAvailability,
} from './settings';

export interface TranslatorCatalogEntry {
  pair: string;
  fromLang: string;
  toLang: string;
  version: string;
  totalBytes: number;
  fileCount: number;
  installed: boolean;
  installedVersion?: string;
  installedBytes: number;
}

export interface TranslatorInstalledSummary {
  pairs: { pair: string; version: string; bytes: number }[];
  totalBytes: number;
}

export interface TranslatorRuntimeState {
  isWorkerActive: boolean;
  isBusy: boolean;
  activeChain?: string[];
  activeEngine?: 'bergamot' | 'webview2';
  webview2Supported: boolean;
  lastError?: string;
}

const TRANSLATION_CACHE_LIMIT = 300;
const textTranslationCache = new LimitedMap<string, ApiFormattedText>(TRANSLATION_CACHE_LIMIT);

let bergamotWorker: Worker | undefined;
let workerMsgSeq = 1;
const workerPending = new Map<number, {
  resolve: (val: any) => void;
  reject: (err: Error) => void;
}>();

const webview2Instances = new Map<string, any>();
const pendingDownloads = new Map<string, Promise<void>>();
let catalogCache: TranslatorCatalogEntry[] | undefined;
let idleUnloadTimer: ReturnType<typeof setTimeout> | undefined;

const runtimeState: TranslatorRuntimeState = {
  isWorkerActive: false,
  isBusy: false,
  webview2Supported: false,
};
const runtimeListeners = new Set<(state: TranslatorRuntimeState) => void>();

let hasProbedWebView2 = false;
async function ensureWebView2Probed(src = 'en', dst = 'ru') {
  if (hasProbedWebView2) return runtimeState.webview2Supported;
  hasProbedWebView2 = true;
  const available = await probeWebView2TranslatorAvailability(src, dst);
  if (runtimeState.webview2Supported !== available) {
    runtimeState.webview2Supported = available;
    notifyRuntimeListeners();
  }
  return available;
}

export async function refreshWebView2TranslatorSupport(sourceLang?: string, targetLang?: string): Promise<boolean> {
  hasProbedWebView2 = true;
  const available = await probeWebView2TranslatorAvailability(sourceLang, targetLang);
  if (runtimeState.webview2Supported !== available) {
    runtimeState.webview2Supported = available;
    notifyRuntimeListeners();
  }
  return available;
}

function notifyRuntimeListeners() {
  const snap: TranslatorRuntimeState = {
    ...runtimeState,
    activeChain: runtimeState.activeChain ? [...runtimeState.activeChain] : undefined,
  };
  runtimeListeners.forEach((cb) => {
    try { cb(snap); } catch {}
  });
}

export function getTranslatorRuntimeState(): TranslatorRuntimeState {
  if (!hasProbedWebView2) {
    void ensureWebView2Probed();
  }
  return {
    ...runtimeState,
    activeChain: runtimeState.activeChain ? [...runtimeState.activeChain] : undefined,
  };
}

export function subscribeTranslatorRuntimeState(
  cb: (state: TranslatorRuntimeState) => void,
): () => void {
  runtimeListeners.add(cb);
  return () => {
    runtimeListeners.delete(cb);
  };
}

function resetIdleUnloadTimer() {
  if (idleUnloadTimer) {
    clearTimeout(idleUnloadTimer);
  }
  const { idleUnloadMinutes } = getTranslatorSettings();
  const delayMs = Math.max(30_000, Math.round(idleUnloadMinutes * 60_000));
  idleUnloadTimer = setTimeout(() => {
    void unloadTranslatorEngine();
  }, delayMs);
}

export async function unloadTranslatorEngine(): Promise<void> {
  if (idleUnloadTimer) {
    clearTimeout(idleUnloadTimer);
    idleUnloadTimer = undefined;
  }

  for (const instance of webview2Instances.values()) {
    try {
      instance?.destroy?.();
    } catch {}
  }
  webview2Instances.clear();

  if (bergamotWorker) {
    const worker = bergamotWorker;
    bergamotWorker = undefined;
    try {
      await new Promise<void>((resolve) => {
        const timeout = setTimeout(() => resolve(), 600);
        const id = workerMsgSeq++;
        workerPending.set(id, {
          resolve: () => {
            clearTimeout(timeout);
            resolve();
          },
          reject: () => {
            clearTimeout(timeout);
            resolve();
          },
        });
        worker.postMessage({ id, type: 'dispose' });
      });
    } catch {}

    workerPending.forEach(({ reject }) => reject(new Error('Translator worker unloaded')));
    workerPending.clear();
    try {
      worker.terminate();
    } catch {}
  }

  runtimeState.isWorkerActive = false;
  runtimeState.isBusy = false;
  runtimeState.activeChain = undefined;
  runtimeState.activeEngine = undefined;
  notifyRuntimeListeners();
}

if (typeof window !== 'undefined') {
  (window as { __ethernetPurgeTranslatorEngine?: VoidFunction }).__ethernetPurgeTranslatorEngine = () => {
    if (!runtimeState.isBusy) {
      void unloadTranslatorEngine();
    }
  };
}

export function normalizeLangCodeForTranslator(rawCode?: string): string | undefined {
  if (!rawCode) return undefined;
  const clean = rawCode.trim().toLowerCase().replace(/_/g, '-');
  if (!clean) return undefined;
  if (clean === 'zh-hant' || clean === 'zh-tw' || clean === 'zh-hk') return 'zh_hant';
  if (clean.startsWith('zh')) return 'zh';
  const base = clean.split('-')[0];
  if (base === 'iw') return 'he';
  if (base === 'in') return 'id';
  return base;
}

export async function getTranslatorCatalog(forceRefresh = false): Promise<TranslatorCatalogEntry[]> {
  const api = window.ethernetDesktop || window.hermesDesktop;
  if (!api?.translatorGetCatalog) {
    return catalogCache || [];
  }
  const list = await api.translatorGetCatalog(forceRefresh);
  if (Array.isArray(list)) {
    catalogCache = list as TranslatorCatalogEntry[];
  }
  return catalogCache || [];
}

export async function getTranslatorInstalledList(): Promise<TranslatorInstalledSummary> {
  const api = window.ethernetDesktop || window.hermesDesktop;
  if (!api?.translatorListInstalled) {
    return { pairs: [], totalBytes: 0 };
  }
  const res = await api.translatorListInstalled();
  return (res as TranslatorInstalledSummary) || { pairs: [], totalBytes: 0 };
}

export function resolveBergamotPairChain(
  catalog: TranslatorCatalogEntry[],
  fromLang: string,
  toLang: string,
): string[] | undefined {
  const direct = `${fromLang}-${toLang}`;
  if (catalog.some((p) => p.pair === direct)) {
    return [direct];
  }
  if (fromLang !== 'en' && toLang !== 'en') {
    const leg1 = `${fromLang}-en`;
    const leg2 = `en-${toLang}`;
    if (catalog.some((p) => p.pair === leg1) && catalog.some((p) => p.pair === leg2)) {
      return [leg1, leg2];
    }
  }
  return undefined;
}

async function ensurePairsDownloaded(pairs: string[]): Promise<void> {
  const api = window.ethernetDesktop || window.hermesDesktop;
  const downloadPair = api?.translatorDownloadPair;
  if (!downloadPair) {
    throw new Error('Desktop bridge unavailable for downloading translation models');
  }

  const installedSummary = await getTranslatorInstalledList();
  const installedSet = new Set(installedSummary.pairs.map((p) => p.pair));
  const missing = pairs.filter((p) => !installedSet.has(p));
  if (!missing.length) return;

  try {
    const lang = getTranslationFn();
    getActions().showNotification({
      message: `${getEthernetString(lang, 'EthernetTranslatorDownloadingModel')} ${missing.join(', ')}`,
    });
  } catch {}

  for (const pair of missing) {
    let dlPromise = pendingDownloads.get(pair);
    if (!dlPromise) {
      dlPromise = (async () => {
        try {
          await downloadPair(pair);
          catalogCache = undefined;
        } finally {
          pendingDownloads.delete(pair);
        }
      })();
      pendingDownloads.set(pair, dlPromise);
    }
    await dlPromise;
  }
}

function getOrCreateBergamotWorker(): Worker {
  if (bergamotWorker) return bergamotWorker;
  const worker = new Worker(new URL('./bergamot.worker.ts', import.meta.url), { type: 'module' });
  worker.addEventListener('message', (event: MessageEvent<any>) => {
    const { id, ok, translations, error } = event.data || {};
    const entry = workerPending.get(id);
    if (!entry) return;
    workerPending.delete(id);
    if (ok) {
      entry.resolve(translations);
    } else {
      entry.reject(new Error(error || 'Bergamot translation failed'));
    }
  });
  worker.addEventListener('error', (err) => {
    runtimeState.lastError = err.message || 'Worker error';
    runtimeState.isWorkerActive = false;
    runtimeState.isBusy = false;
    notifyRuntimeListeners();
    workerPending.forEach(({ reject }) => reject(new Error(runtimeState.lastError)));
    workerPending.clear();
  });
  bergamotWorker = worker;
  runtimeState.isWorkerActive = true;
  notifyRuntimeListeners();
  return worker;
}

async function translateViaBergamot(
  fromLang: string,
  toLang: string,
  texts: string[],
  html = true,
): Promise<string[]> {
  const catalog = await getTranslatorCatalog(false);
  const chain = resolveBergamotPairChain(catalog, fromLang, toLang);
  if (!chain) {
    throw new Error(`No local Bergamot model available for ${fromLang} -> ${toLang}`);
  }

  await ensurePairsDownloaded(chain);

  const worker = getOrCreateBergamotWorker();
  runtimeState.isBusy = true;
  runtimeState.activeEngine = 'bergamot';
  runtimeState.activeChain = chain;
  runtimeState.lastError = undefined;
  notifyRuntimeListeners();

  try {
    const id = workerMsgSeq++;
    const result = await new Promise<string[]>((resolve, reject) => {
      workerPending.set(id, { resolve, reject });
      worker.postMessage({
        id,
        type: 'translate',
        fromLang,
        toLang,
        pairs: chain,
        texts,
        html,
      });
    });
    return result;
  } finally {
    runtimeState.isBusy = false;
    notifyRuntimeListeners();
    resetIdleUnloadTimer();
  }
}

async function tryTranslateViaWebView2(
  fromLang: string,
  toLang: string,
  texts: string[],
): Promise<string[] | undefined> {
  if (!isWebView2TranslatorApiSupported()) return undefined;
  const TranslatorApi = (window as unknown as { Translator?: any }).Translator;
  if (!TranslatorApi) return undefined;
  const bcpFrom = fromLang === 'zh_hant' ? 'zh-Hant' : fromLang;
  const bcpTo = toLang === 'zh_hant' ? 'zh-Hant' : toLang;

  let availability: string;
  try {
    availability = await TranslatorApi.availability({
      sourceLanguage: bcpFrom,
      targetLanguage: bcpTo,
    });
  } catch {
    return undefined;
  }

  if (availability !== 'available' && availability !== 'downloadable' && availability !== 'downloading') {
    runtimeState.webview2Supported = false;
    notifyRuntimeListeners();
    return undefined;
  }

  const key = `${bcpFrom}->${bcpTo}`;
  let instance = webview2Instances.get(key);
  if (!instance) {
    instance = await TranslatorApi.create({
      sourceLanguage: bcpFrom,
      targetLanguage: bcpTo,
    });
    webview2Instances.set(key, instance);
  }

  runtimeState.isBusy = true;
  runtimeState.activeEngine = 'webview2';
  runtimeState.activeChain = [key];
  notifyRuntimeListeners();

  try {
    const results: string[] = [];
    for (const paragraph of texts) {
      if (!paragraph || !paragraph.trim()) {
        results.push(paragraph);
        continue;
      }
      const out = await instance.translate(paragraph);
      results.push(typeof out === 'string' ? out : paragraph);
    }
    return results;
  } finally {
    runtimeState.isBusy = false;
    notifyRuntimeListeners();
    resetIdleUnloadTimer();
  }
}

function guessLanguageByScript(text: string, targetLang: string): string | undefined {
  if (/[\u0400-\u04FF]/.test(text)) return 'ru';
  if (/[\u3040-\u30FF]/.test(text)) return 'ja';
  if (/[\uAC00-\uD7AF]/.test(text)) return 'ko';
  if (/[\u4E00-\u9FFF]/.test(text)) return 'zh';
  if (/[\u0600-\u06FF]/.test(text)) return 'ar';
  if (/[\u0590-\u05FF]/.test(text)) return 'he';
  if (/[\u0370-\u03FF]/.test(text)) return 'el';
  if (/[A-Za-z]/.test(text)) {
    return targetLang !== 'en' ? 'en' : 'ru';
  }
  return undefined;
}

async function detectMessageSourceLanguage(
  text: string,
  targetLang: string,
  explicitSource?: string,
  fallbackLang?: string,
): Promise<string | undefined> {
  if (explicitSource && explicitSource !== 'auto') {
    return normalizeLangCodeForTranslator(explicitSource);
  }
  const sample = text.trim();
  if (sample.length >= 4) {
    try {
      const detected = await detectLanguage(sample, 0.12);
      const norm = normalizeLangCodeForTranslator(detected);
      if (norm) return norm;
    } catch {}
  }
  return normalizeLangCodeForTranslator(fallbackLang) || guessLanguageByScript(sample, targetLang);
}

interface PreparedWorkItem {
  originalIndex: number;
  formatted: ApiFormattedText;
  textExtraction: ProtectedExtraction;
  htmlExtraction: ProtectedExtraction;
  cacheKey: string;
  sourceLang?: string;
}

export async function translateFormattedMessages(
  formattedMessages: (ApiFormattedText | undefined)[],
  toLanguageCode: string,
  chatDetectedLanguage?: string,
): Promise<ApiFormattedText[]> {
  const settings = getTranslatorSettings();
  const targetLang = normalizeLangCodeForTranslator(toLanguageCode || settings.targetLanguage) || 'en';

  const results: ApiFormattedText[] = formattedMessages.map((m) => m || { text: '' });
  const workBySourceLang = new Map<string, PreparedWorkItem[]>();

  for (let i = 0; i < formattedMessages.length; i++) {
    const formatted = formattedMessages[i];
    if (!formatted?.text?.trim()) {
      continue;
    }

    const htmlExtraction = extractProtectedText(formatted, 'html');
    if (!htmlExtraction.hasTranslatableContent) {
      results[i] = formatted;
      continue;
    }

    const textExtraction = extractProtectedText(formatted, 'text');
    const plainForDetect = textExtraction.paragraphs
      .map((p) => p.replace(/\[ETH\d+\]/g, ' '))
      .join(' ')
      .trim();

    const sourceLang = await detectMessageSourceLanguage(
      plainForDetect,
      targetLang,
      settings.sourceLanguage,
      chatDetectedLanguage,
    );
    if (!sourceLang || sourceLang === targetLang) {
      results[i] = formatted;
      continue;
    }

    const cacheKey = `${settings.provider}:${sourceLang}->${targetLang}:${formatted.text}`;
    const cached = textTranslationCache.get(cacheKey);
    if (cached) {
      textTranslationCache.delete(cacheKey);
      textTranslationCache.set(cacheKey, cached);
      results[i] = cached;
      continue;
    }

    const bucket = workBySourceLang.get(sourceLang) || [];
    bucket.push({
      originalIndex: i,
      formatted,
      textExtraction,
      htmlExtraction,
      cacheKey,
      sourceLang,
    });
    workBySourceLang.set(sourceLang, bucket);
  }

  for (const [sourceLang, items] of workBySourceLang.entries()) {
    const buildBatch = (useHtml: boolean) => {
      const flatParagraphs: string[] = [];
      const sliceRanges: {
        item: PreparedWorkItem;
        extraction: ProtectedExtraction;
        start: number;
        count: number;
      }[] = [];

      for (const item of items) {
        const extraction = useHtml ? item.htmlExtraction : item.textExtraction;
        const start = flatParagraphs.length;
        const count = extraction.paragraphs.length;
        flatParagraphs.push(...extraction.paragraphs);
        sliceRanges.push({ item, extraction, start, count });
      }
      return { flatParagraphs, sliceRanges };
    };

    let translatedFlat: string[] | undefined;
    let usedSliceRanges: ReturnType<typeof buildBatch>['sliceRanges'] | undefined;

    if (settings.provider === 'webview2' || settings.provider === 'auto') {
      const wvBatch = buildBatch(false);
      try {
        translatedFlat = await tryTranslateViaWebView2(sourceLang, targetLang, wvBatch.flatParagraphs);
        if (translatedFlat) {
          usedSliceRanges = wvBatch.sliceRanges;
        }
      } catch {
        translatedFlat = undefined;
      }
      if (!translatedFlat && settings.provider === 'webview2') {
        throw new Error(`WebView2 Translator unavailable for ${sourceLang} -> ${targetLang}`);
      }
    }

    if (!translatedFlat) {
      const bergamotBatch = buildBatch(true);
      translatedFlat = await translateViaBergamot(sourceLang, targetLang, bergamotBatch.flatParagraphs, true);
      usedSliceRanges = bergamotBatch.sliceRanges;
    }

    for (const { item, extraction, start, count } of usedSliceRanges!) {
      const translatedParagraphs = translatedFlat.slice(start, start + count);
      const restored = restoreProtectedText(translatedParagraphs, extraction);
      textTranslationCache.set(item.cacheKey, restored);
      results[item.originalIndex] = restored;
    }
  }

  return results;
}
