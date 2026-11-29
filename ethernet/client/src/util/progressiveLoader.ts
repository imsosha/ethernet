import { ApiMediaFormat } from '../api/types';

import { callApi } from '../api/gramjs';

const MB = 1024 * 1024;
const DEFAULT_PART_SIZE = 0.25 * MB;
const MAX_END_TO_CACHE = 2 * MB - 1; // Cache at most the first 2 MB of each file
const MAX_BUFFER_CACHE_BYTES = 16 * MB;
const MAX_SIZE_CACHE_ENTRIES = 200;

const bufferCache = new Map<string, ArrayBuffer>();
const sizeCache = new Map<string, number>();
const pendingRequests = new Map<string, Promise<{ arrayBuffer?: ArrayBuffer; fullSize?: number } | undefined>>();
let totalBufferCacheBytes = 0;

function setBufferCache(key: string, buffer: ArrayBuffer) {
  if (buffer.byteLength > MAX_BUFFER_CACHE_BYTES) return;

  const existing = bufferCache.get(key);
  if (existing) {
    totalBufferCacheBytes = Math.max(0, totalBufferCacheBytes - existing.byteLength);
    bufferCache.delete(key);
  }

  bufferCache.set(key, buffer);
  totalBufferCacheBytes += buffer.byteLength;

  while (totalBufferCacheBytes > MAX_BUFFER_CACHE_BYTES && bufferCache.size > 0) {
    const oldest = bufferCache.entries().next().value as [string, ArrayBuffer] | undefined;
    if (!oldest) break;
    bufferCache.delete(oldest[0]);
    totalBufferCacheBytes = Math.max(0, totalBufferCacheBytes - oldest[1].byteLength);
  }
}

function setSizeCache(url: string, size: number) {
  if (sizeCache.has(url)) {
    sizeCache.delete(url);
  }
  sizeCache.set(url, size);
  while (sizeCache.size > MAX_SIZE_CACHE_ENTRIES) {
    const oldestKey = sizeCache.keys().next().value as string | undefined;
    if (!oldestKey) break;
    sizeCache.delete(oldestKey);
  }
}

export function purgeProgressiveCache() {
  bufferCache.clear();
  totalBufferCacheBytes = 0;
  while (sizeCache.size > 50) {
    const oldestKey = sizeCache.keys().next().value as string | undefined;
    if (!oldestKey) break;
    sizeCache.delete(oldestKey);
  }
}

export async function* makeProgressiveLoader(
  url: string,
  start = 0,
  chunkSize = DEFAULT_PART_SIZE,
): AsyncGenerator<ArrayBuffer, void, undefined> {
  const match = url.match(/fileSize=(\d+)/);
  let fileSize;
  if (match) {
    fileSize = match && Number(match[1]);
  } else {
    fileSize = sizeCache.get(url);
  }

  while (true) {
    if (fileSize && start >= fileSize) return;

    let end = start + chunkSize - 1;
    if (fileSize && end > fileSize) {
      end = fileSize - 1;
    }

    // Check if we have the chunk in memory
    const cacheKey = `${url}:${start}-${end}`;
    let arrayBuffer = bufferCache.get(cacheKey);
    if (arrayBuffer) {
      bufferCache.delete(cacheKey);
      bufferCache.set(cacheKey, arrayBuffer);
    }

    if (!arrayBuffer) {
      let request = pendingRequests.get(cacheKey);
      if (!request) {
        request = callApi('downloadMedia', {
          mediaFormat: ApiMediaFormat.Progressive,
          url,
          start,
          end,
        });

        pendingRequests.set(cacheKey, request);
      }

      const result = await request.finally(() => {
        pendingRequests.delete(cacheKey);
      });

      if (!result?.arrayBuffer) return;

      // If fileSize is not yet defined, retrieve it from the first chunk's response
      if (result.fullSize && !fileSize) {
        fileSize = result.fullSize;
        setSizeCache(url, result.fullSize);
      }

      // Store the chunk in memory
      arrayBuffer = result.arrayBuffer;

      // Cache the first 2 MB of each file within the byte budget
      if (end <= MAX_END_TO_CACHE) {
        setBufferCache(cacheKey, result.arrayBuffer);
      }
    }

    // Yield the chunk data
    yield arrayBuffer;

    start = end + 1;
  }
}
