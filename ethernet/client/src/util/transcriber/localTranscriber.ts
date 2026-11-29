import type { ApiMessage } from '../../api/types';
import { ApiMediaFormat } from '../../api/types';
import { getActions } from '../../global';

import { getMediaHash, getVideoMediaHash } from '../../global/helpers';
import { getCurrentTabId } from '../establishMultitabRole';
import { getEthernetString } from '../ethernetLang';
import { getTranslationFn } from '../localization';
import * as mediaLoader from '../mediaLoader';
import LimitedMap from '../primitives/LimitedMap';
import { decodeMediaToMono16k } from './audioDecode';
import { getTranscriberSettings, type WhisperModelId } from './settings';

export interface WhisperModelInfo {
  id: WhisperModelId;
  name: string;
  repo: string;
  estimatedBytes: number;
  installed: boolean;
  installedBytes: number;
}

export interface TranscriberModelsSummary {
  models: WhisperModelInfo[];
  totalBytes: number;
}

export interface TranscriberRuntimeState {
  isWorkerActive: boolean;
  isBusy: boolean;
  activeModel?: string;
  lastError?: string;
}

const TRANSCRIPTION_CACHE_LIMIT = 200;
const transcriptionCache = new LimitedMap<string, string>(TRANSCRIPTION_CACHE_LIMIT);

let whisperWorker: Worker | undefined;
let workerMsgSeq = 1;
const workerPending = new Map<number, {
  resolve: (val: any) => void;
  reject: (err: Error) => void;
}>();

const pendingDownloads = new Map<string, Promise<void>>();
let idleUnloadTimer: ReturnType<typeof setTimeout> | undefined;

const runtimeState: TranscriberRuntimeState = {
  isWorkerActive: false,
  isBusy: false,
};
const runtimeListeners = new Set<(state: TranscriberRuntimeState) => void>();

function notifyRuntimeListeners() {
  const snap: TranscriberRuntimeState = { ...runtimeState };
  runtimeListeners.forEach((cb) => {
    try { cb(snap); } catch {}
  });
}

export function getTranscriberRuntimeState(): TranscriberRuntimeState {
  return { ...runtimeState };
}

export function subscribeTranscriberRuntimeState(
  cb: (state: TranscriberRuntimeState) => void,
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
  const { idleUnloadMinutes } = getTranscriberSettings();
  const delayMs = Math.max(30_000, Math.round(idleUnloadMinutes * 60_000));
  idleUnloadTimer = setTimeout(() => {
    void unloadTranscriberEngine();
  }, delayMs);
}

export async function unloadTranscriberEngine(): Promise<void> {
  if (idleUnloadTimer) {
    clearTimeout(idleUnloadTimer);
    idleUnloadTimer = undefined;
  }

  if (whisperWorker) {
    const worker = whisperWorker;
    whisperWorker = undefined;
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

    workerPending.forEach(({ reject }) => reject(new Error('Transcriber worker unloaded')));
    workerPending.clear();
    try {
      worker.terminate();
    } catch {}
  }

  runtimeState.isWorkerActive = false;
  runtimeState.isBusy = false;
  runtimeState.activeModel = undefined;
  notifyRuntimeListeners();
}

if (typeof window !== 'undefined') {
  (window as { __ethernetPurgeTranscriberEngine?: VoidFunction }).__ethernetPurgeTranscriberEngine = () => {
    if (!runtimeState.isBusy) {
      void unloadTranscriberEngine();
    }
  };
}

export async function getTranscriberModels(): Promise<TranscriberModelsSummary> {
  const api = window.ethernetDesktop || window.hermesDesktop;
  if (!api?.transcriberListModels) {
    return { models: [], totalBytes: 0 };
  }
  const res = await api.transcriberListModels();
  return (res as TranscriberModelsSummary) || { models: [], totalBytes: 0 };
}

async function ensureWhisperModelInstalled(modelId: WhisperModelId): Promise<void> {
  const api = window.ethernetDesktop || window.hermesDesktop;
  const downloadModel = api?.transcriberDownloadModel;
  if (!downloadModel) {
    throw new Error('Desktop bridge unavailable for downloading speech recognition models');
  }

  const summary = await getTranscriberModels();
  const info = summary.models.find((m) => m.id === modelId);
  if (info?.installed) return;

  try {
    const lang = getTranslationFn();
    getActions().showNotification({
      message: `${getEthernetString(lang, 'EthernetTranscriberDownloadingModel')} ${info?.name || modelId}`,
      tabId: getCurrentTabId(),
    });
  } catch {}

  let dlPromise = pendingDownloads.get(modelId);
  if (!dlPromise) {
    dlPromise = (async () => {
      try {
        await downloadModel(modelId);
      } finally {
        pendingDownloads.delete(modelId);
      }
    })();
    pendingDownloads.set(modelId, dlPromise);
  }
  await dlPromise;
}

function getOrCreateWhisperWorker(): Worker {
  if (whisperWorker) return whisperWorker;
  const worker = new Worker(new URL('./whisper.worker.ts', import.meta.url), { type: 'module' });
  worker.addEventListener('message', (event: MessageEvent<any>) => {
    const { id, ok, text, error } = event.data || {};
    const entry = workerPending.get(id);
    if (!entry) return;
    workerPending.delete(id);
    if (ok) {
      entry.resolve(text);
    } else {
      entry.reject(new Error(error || 'Whisper transcription failed'));
    }
  });
  worker.addEventListener('error', (err) => {
    runtimeState.lastError = err.message || 'Transcriber worker error';
    runtimeState.isWorkerActive = false;
    runtimeState.isBusy = false;
    notifyRuntimeListeners();
    workerPending.forEach(({ reject }) => reject(new Error(runtimeState.lastError)));
    workerPending.clear();
  });
  whisperWorker = worker;
  runtimeState.isWorkerActive = true;
  notifyRuntimeListeners();
  return worker;
}

async function loadMessageMediaBuffer(message: ApiMessage): Promise<{ buffer: ArrayBuffer; isVoice: boolean }> {
  const voice = message.content.voice;
  const roundVideo = message.content.video?.isRound ? message.content.video : undefined;

  let mediaUrl: string | undefined;
  let isVoice = false;

  if (voice) {
    isVoice = true;
    mediaUrl = getMediaHash(voice, 'inline');
  } else if (roundVideo) {
    mediaUrl = roundVideo.blobUrl || getVideoMediaHash(roundVideo, 'inline');
  } else {
    throw new Error('Message does not contain a voice note or round video');
  }

  let prepared: unknown = roundVideo?.blobUrl;
  if (!prepared && mediaUrl) {
    prepared = await mediaLoader.fetch(mediaUrl, ApiMediaFormat.BlobUrl);
  }
  if (typeof prepared !== 'string' || !prepared) {
    throw new Error('Failed to load audio/video media for transcription');
  }

  const res = await fetch(prepared);
  if (!res.ok) {
    throw new Error(`Failed to read media blob: ${res.status}`);
  }
  const buffer = await res.arrayBuffer();
  return { buffer, isVoice };
}

export async function transcribeMessageMedia(message: ApiMessage): Promise<string> {
  const settings = getTranscriberSettings();
  const cacheKey = `${settings.model}:${settings.language}:${message.chatId}:${message.id}`;
  const cached = transcriptionCache.get(cacheKey);
  if (cached !== undefined) {
    return cached;
  }

  await ensureWhisperModelInstalled(settings.model);
  const { buffer, isVoice } = await loadMessageMediaBuffer(message);
  const pcm = await decodeMediaToMono16k(buffer, isVoice);

  const worker = getOrCreateWhisperWorker();
  runtimeState.isBusy = true;
  runtimeState.activeModel = settings.model;
  runtimeState.lastError = undefined;
  notifyRuntimeListeners();

  try {
    const id = workerMsgSeq++;
    const text = await new Promise<string>((resolve, reject) => {
      workerPending.set(id, { resolve, reject });
      worker.postMessage(
        {
          id,
          type: 'transcribe',
          model: settings.model,
          language: settings.language,
          pcm,
        },
        [pcm.buffer],
      );
    });
    const cleanText = (text || '').trim();
    if (cleanText) {
      transcriptionCache.set(cacheKey, cleanText);
    }
    return cleanText;
  } finally {
    runtimeState.isBusy = false;
    notifyRuntimeListeners();
    resetIdleUnloadTimer();
  }
}
