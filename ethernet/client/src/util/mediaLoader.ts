import type {
  ApiOnProgress,
  ApiParsedMedia,
  ApiPreparedMedia,
} from '../api/types';
import {
  ApiMediaFormat,
} from '../api/types';

import {
  DEBUG, MEDIA_CACHE_DISABLED, MEDIA_CACHE_NAME,
  MEDIA_CACHE_NAME_AVATARS,
} from '../config';
import { callApi, cancelApiProgress } from '../api/gramjs';
import {
  IS_OPUS_SUPPORTED, IS_PROGRESSIVE_SUPPORTED,
} from './browser/windowEnvironment';
import * as cacheApi from './cacheApi';
import { fetchBlob } from './files';
import { ACCOUNT_SLOT } from './multiaccount';
import { oggToWav } from './oggToWav';
import { purgeProgressiveCache } from './progressiveLoader';

const asCacheApiType = {
  [ApiMediaFormat.BlobUrl]: cacheApi.Type.Blob,
  [ApiMediaFormat.Text]: cacheApi.Type.Text,
  [ApiMediaFormat.DownloadUrl]: undefined,
  [ApiMediaFormat.Progressive]: undefined,
};

const PROGRESSIVE_URL_PREFIX = './progressive/';
const DOWNLOAD_URL_PREFIX = './download/';
const MAX_MEDIA_RETRIES = 5;
const MAX_MEMORY_CACHE_ENTRIES = 600;
const PURGE_TARGET_CACHE_ENTRIES = 256;
const MAX_MEMORY_CACHE_BYTES = 48 * 1024 * 1024;
const PURGE_TARGET_CACHE_BYTES = 16 * 1024 * 1024;
const MAX_INACTIVE_SINGLE_BLOB_BYTES = 8 * 1024 * 1024;
const RECENT_CACHE_GRACE_MS = 15_000;
const memoryCache = new Map<string, ApiPreparedMedia>();
const memoryCacheBytes = new Map<string, number>();
const memoryCacheTouchedAt = new Map<string, number>();
let totalMemoryCacheBytes = 0;
const fetchPromises = new Map<string, Promise<ApiPreparedMedia | undefined>>();
const progressCallbacks = new Map<string, Map<string, ApiOnProgress>>();
const cancellableCallbacks = new Map<string, ApiOnProgress>();

function getActiveBlobUrls(): Set<string> {
  const active = new Set<string>();
  if (typeof document === 'undefined') return active;
  document.querySelectorAll(
    'img[src^="blob:"], video[src^="blob:"], audio[src^="blob:"], source[src^="blob:"]',
  ).forEach((el) => {
    const src = el.getAttribute('src');
    if (src) active.add(src);
  });
  return active;
}

function revokeMediaValue(val: ApiPreparedMedia | undefined) {
  if (typeof val === 'string' && val.startsWith('blob:')) {
    URL.revokeObjectURL(val);
  }
}

function estimateMediaBytes(media: unknown): number {
  if (media instanceof Blob) return media.size;
  if (typeof media === 'string') return media.length * 2;
  if (media instanceof ArrayBuffer) return media.byteLength;
  return 0;
}

function deleteMemoryCacheEntry(key: string, shouldRevoke = true) {
  const existing = memoryCache.get(key);
  if (existing !== undefined && shouldRevoke) {
    revokeMediaValue(existing);
  }
  memoryCache.delete(key);
  memoryCacheTouchedAt.delete(key);
  const trackedBytes = memoryCacheBytes.get(key) || 0;
  if (trackedBytes > 0) {
    totalMemoryCacheBytes = Math.max(0, totalMemoryCacheBytes - trackedBytes);
  }
  memoryCacheBytes.delete(key);
}

function evictMemoryCacheTo(targetEntries: number, targetBytes: number, evictLargeInactive = false) {
  if (memoryCache.size <= targetEntries && totalMemoryCacheBytes <= targetBytes && !evictLargeInactive) {
    return;
  }
  const activeUrls = getActiveBlobUrls();
  const now = Date.now();
  for (const [key, value] of Array.from(memoryCache.entries())) {
    if (typeof value === 'string' && activeUrls.has(value)) continue;
    if (now - (memoryCacheTouchedAt.get(key) || 0) < RECENT_CACHE_GRACE_MS) continue;
    const entryBytes = memoryCacheBytes.get(key) || 0;
    const overLimit = memoryCache.size > targetEntries || totalMemoryCacheBytes > targetBytes;
    const isLargeInactive = evictLargeInactive && entryBytes > MAX_INACTIVE_SINGLE_BLOB_BYTES;
    if (!overLimit && !isLargeInactive) {
      if (!evictLargeInactive) break;
      continue;
    }
    deleteMemoryCacheEntry(key, true);
  }
}

function setMemoryCache(url: string, value: ApiPreparedMedia, byteSize = 0) {
  if (memoryCache.has(url)) {
    const oldVal = memoryCache.get(url);
    deleteMemoryCacheEntry(url, oldVal !== value);
  }
  memoryCache.set(url, value);
  memoryCacheTouchedAt.set(url, Date.now());
  if (byteSize > 0) {
    memoryCacheBytes.set(url, byteSize);
    totalMemoryCacheBytes += byteSize;
  }
  if (memoryCache.size > MAX_MEMORY_CACHE_ENTRIES || totalMemoryCacheBytes > MAX_MEMORY_CACHE_BYTES) {
    evictMemoryCacheTo(
      Math.floor(MAX_MEMORY_CACHE_ENTRIES * 0.75),
      Math.floor(MAX_MEMORY_CACHE_BYTES * 0.75),
    );
  }
}

export function purgeUnusedMemoryCache() {
  evictMemoryCacheTo(PURGE_TARGET_CACHE_ENTRIES, PURGE_TARGET_CACHE_BYTES, true);
  purgeProgressiveCache();
  if (typeof window !== 'undefined') {
    const purgeTLottie = (window as { __ethernetPurgeTLottieCache?: VoidFunction }).__ethernetPurgeTLottieCache;
    if (typeof purgeTLottie === 'function') {
      try {
        purgeTLottie();
      } catch {}
    }
    const purgeTranslator = (
      window as { __ethernetPurgeTranslatorEngine?: VoidFunction }
    ).__ethernetPurgeTranslatorEngine;
    if (typeof purgeTranslator === 'function') {
      try {
        purgeTranslator();
      } catch {}
    }
    const purgeTranscriber = (
      window as { __ethernetPurgeTranscriberEngine?: VoidFunction }
    ).__ethernetPurgeTranscriberEngine;
    if (typeof purgeTranscriber === 'function') {
      try {
        purgeTranscriber();
      } catch {}
    }
  }
}

if (typeof window !== 'undefined') {
  (window as { __ethernetPurgeMediaCache?: VoidFunction }).__ethernetPurgeMediaCache = purgeUnusedMemoryCache;
}

export function fetch<T extends ApiMediaFormat>(
  url: string,
  mediaFormat: T,
  isHtmlAllowed = false,
  onProgress?: ApiOnProgress,
  callbackUniqueId?: string,
): Promise<ApiPreparedMedia> {
  if (mediaFormat === ApiMediaFormat.Progressive) {
    return (
      IS_PROGRESSIVE_SUPPORTED
        ? Promise.resolve(getProgressiveUrl(url))
        : fetch(url, ApiMediaFormat.BlobUrl, isHtmlAllowed, onProgress, callbackUniqueId)
    );
  }

  if (mediaFormat === ApiMediaFormat.DownloadUrl) {
    return (
      IS_PROGRESSIVE_SUPPORTED
        ? Promise.resolve(getDownloadUrl(url))
        : fetch(url, ApiMediaFormat.BlobUrl, isHtmlAllowed, onProgress, callbackUniqueId)
    );
  }

  if (!fetchPromises.has(url)) {
    const promise = fetchFromCacheOrRemote(url, mediaFormat, isHtmlAllowed)
      .catch((err) => {
        if (DEBUG) {
          // eslint-disable-next-line no-console
          console.warn(err);
        }

        return undefined;
      })
      .finally(() => {
        fetchPromises.delete(url);
        progressCallbacks.delete(url);
        cancellableCallbacks.delete(url);
      });

    fetchPromises.set(url, promise);
  }

  if (onProgress && callbackUniqueId) {
    let activeCallbacks = progressCallbacks.get(url);
    if (!activeCallbacks) {
      activeCallbacks = new Map<string, ApiOnProgress>();
      progressCallbacks.set(url, activeCallbacks);
    }
    activeCallbacks.set(callbackUniqueId, onProgress);
  }

  return fetchPromises.get(url) as Promise<ApiPreparedMedia>;
}

export function getFromMemory(url: string) {
  const cached = memoryCache.get(url);
  if (cached !== undefined) {
    memoryCache.delete(url);
    memoryCache.set(url, cached);
    memoryCacheTouchedAt.set(url, Date.now());
  }
  return cached as ApiPreparedMedia;
}

export function cancelProgress(progressCallback: ApiOnProgress) {
  progressCallbacks.forEach((map, url) => {
    map.forEach((callback) => {
      if (callback === progressCallback) {
        const parentCallback = cancellableCallbacks.get(url);
        if (!parentCallback) return;

        cancelApiProgress(parentCallback);
        cancellableCallbacks.delete(url);
        progressCallbacks.delete(url);
        return;
      }
    });
  });
}

export function removeCallback(url: string, callbackUniqueId: string) {
  const callbacks = progressCallbacks.get(url);
  if (!callbacks) return;
  callbacks.delete(callbackUniqueId);
}

export function getProgressiveUrl(url: string) {
  const base = new URL(`${PROGRESSIVE_URL_PREFIX}${url}`, window.location.href);
  if (ACCOUNT_SLOT) base.searchParams.set('account', ACCOUNT_SLOT.toString());
  return base.href;
}

function getDownloadUrl(url: string) {
  const base = new URL(`${DOWNLOAD_URL_PREFIX}${url}`, window.location.href);
  if (ACCOUNT_SLOT) base.searchParams.set('account', ACCOUNT_SLOT.toString());
  return base.href;
}

async function fetchFromCacheOrRemote(
  url: string, mediaFormat: ApiMediaFormat, isHtmlAllowed: boolean, retryNumber = 0,
): Promise<string> {
  if (!MEDIA_CACHE_DISABLED) {
    const cacheName = url.startsWith('avatar') ? MEDIA_CACHE_NAME_AVATARS : MEDIA_CACHE_NAME;
    const cached = await cacheApi.fetch(cacheName, url, asCacheApiType[mediaFormat]!, isHtmlAllowed);

    if (cached) {
      let media = cached;

      if (cached.type === 'audio/ogg' && !IS_OPUS_SUPPORTED) {
        media = await oggToWav(media);
      }

      const prepared = prepareMedia(media);

      setMemoryCache(url, prepared, estimateMediaBytes(media));

      return prepared;
    }
  }

  const onProgress = makeOnProgress(url);
  cancellableCallbacks.set(url, onProgress);

  const remote = await callApi('downloadMedia', { url, mediaFormat, isHtmlAllowed }, onProgress);
  if (!remote) {
    if (retryNumber >= MAX_MEDIA_RETRIES) {
      throw new Error(`Failed to fetch media ${url}`);
    }
    await new Promise((resolve) => {
      setTimeout(resolve, getRetryTimeout(retryNumber));
    });
    // eslint-disable-next-line no-console
    if (DEBUG) console.debug(`Retrying to fetch media ${url}`);
    return fetchFromCacheOrRemote(url, mediaFormat, isHtmlAllowed, retryNumber + 1);
  }

  const { mimeType } = remote;
  let rawMedia: Exclude<ApiParsedMedia, ArrayBuffer> = remote.dataBlob;
  let prepared = prepareMedia(rawMedia);

  if (mimeType === 'audio/ogg' && !IS_OPUS_SUPPORTED) {
    const blob = await fetchBlob(prepared);
    URL.revokeObjectURL(prepared);
    const media = await oggToWav(blob);
    rawMedia = media;
    prepared = prepareMedia(media);
  }

  setMemoryCache(url, prepared, estimateMediaBytes(rawMedia));

  return prepared;
}

export async function unload(url: string) {
  deleteMemoryCacheEntry(url, true);
  if (!MEDIA_CACHE_DISABLED) {
    const cacheName = url.startsWith('avatar') ? MEDIA_CACHE_NAME_AVATARS : MEDIA_CACHE_NAME;
    await cacheApi.remove(cacheName, url);
  }
}

function makeOnProgress(url: string) {
  const onProgress: ApiOnProgress = (progress: number) => {
    progressCallbacks.get(url)?.forEach((callback) => {
      callback(progress);
      if (callback.isCanceled) {
        onProgress.isCanceled = true;
        deleteMemoryCacheEntry(url, true);
      }
    });
  };

  return onProgress;
}

function prepareMedia(mediaData: Exclude<ApiParsedMedia, ArrayBuffer>): ApiPreparedMedia {
  if (mediaData instanceof Blob) {
    return URL.createObjectURL(mediaData);
  }

  return mediaData;
}

if (IS_PROGRESSIVE_SUPPORTED) {
  navigator.serviceWorker.addEventListener('message', async (e) => {
    const { type, messageId, params } = e.data as {
      type: string;
      messageId: string;
      params: { url: string; start: number; end: number };
    };

    if (type !== 'requestPart') {
      return;
    }

    async function downloadWithRetry(retryNumber = 0) {
      const result = await callApi('downloadMedia', { mediaFormat: ApiMediaFormat.Progressive, ...params });
      if (!result) {
        if (retryNumber >= MAX_MEDIA_RETRIES) {
          if (DEBUG) {
            // eslint-disable-next-line no-console
            console.warn(`Failed to download media part after ${MAX_MEDIA_RETRIES} retries:`, params.url);
          }
          return undefined;
        }
        await new Promise((resolve) => {
          setTimeout(resolve, getRetryTimeout(retryNumber));
        });
        if (DEBUG) {
          // eslint-disable-next-line no-console
          console.debug(`Retrying to download media part ${params.url}, attempt ${retryNumber + 1}`);
        }
        return downloadWithRetry(retryNumber + 1);
      }
      return result;
    }

    const result = await downloadWithRetry();
    if (!result) {
      return;
    }

    const { arrayBuffer, mimeType, fullSize } = result;

    navigator.serviceWorker.controller!.postMessage({
      type: 'partResponse',
      messageId,
      result: {
        arrayBuffer,
        mimeType,
        fullSize,
      },
    }, [arrayBuffer!]);
  });
}

function getRetryTimeout(retryNumber: number) {
  // 250ms, 500ms, 1s, 2s, 4s
  return 250 * 2 ** retryNumber;
}
