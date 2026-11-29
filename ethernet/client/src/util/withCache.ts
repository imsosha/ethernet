const cache = new WeakMap<AnyFunction, Map<string, any>>();
const MAX_CACHE_ENTRIES = 1000;

export default function withCache<T extends AnyFunction>(fn: T) {
  return (...args: Parameters<T>): ReturnType<T> => {
    let fnCache = cache.get(fn);
    const cacheKey = args.map(String).join('_');

    if (fnCache) {
      if (fnCache.has(cacheKey)) {
        const cached = fnCache.get(cacheKey);
        fnCache.delete(cacheKey);
        fnCache.set(cacheKey, cached);
        return cached;
      }
    } else {
      fnCache = new Map();
      cache.set(fn, fnCache);
    }

    const newValue = fn(...args);

    if (fnCache.size >= MAX_CACHE_ENTRIES) {
      const oldestKey = fnCache.keys().next().value;
      if (oldestKey !== undefined) {
        fnCache.delete(oldestKey);
      }
    }
    fnCache.set(cacheKey, newValue);

    return newValue;
  };
}
