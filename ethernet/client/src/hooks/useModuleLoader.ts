import { useEffect } from '../lib/teact/teact';

import type { BundleModules, Bundles } from '../util/moduleLoader';

import { DEBUG } from '../config';
import { addLoadListener, getModuleFromMemory, loadModule } from '../util/moduleLoader';
import useForceUpdate from './useForceUpdate';

const RETRY_DELAYS_MS = [500, 1500];
const CHUNK_RELOAD_KEY = 'ethernet_chunk_reload_ts';
const CHUNK_RELOAD_COOLDOWN_MS = 30000;

function isStaleChunkError(err: unknown) {
  const msg = err instanceof Error ? err.message : String(err || '');
  return /Failed to fetch dynamically imported module|Unable to preload CSS|Importing a module script failed/i.test(msg);
}

const useModuleLoader = <B extends Bundles, M extends BundleModules<B>>(
  bundleName: B, moduleName: M, noLoad = false, autoUpdate = false,
) => {
  const module = getModuleFromMemory(bundleName, moduleName);
  const forceUpdate = useForceUpdate();

  useEffect(() => {
    if (!autoUpdate) {
      return undefined;
    }

    return addLoadListener(forceUpdate);
  }, [autoUpdate, forceUpdate]);

  useEffect(() => {
    if (noLoad || module) {
      return undefined;
    }

    let isCancelled = false;
    let retryTimer: number | undefined;
    let attempt = 0;

    const tryLoad = () => {
      if (isCancelled) return;
      if (DEBUG) {
        // eslint-disable-next-line no-console
        console.log('Module load triggered', bundleName, moduleName);
      }
      loadModule(bundleName)
        .then(() => {
          if (!isCancelled) {
            forceUpdate();
          }
        })
        .catch((err) => {
          if (isCancelled) return;
          if (attempt < RETRY_DELAYS_MS.length) {
            const delay = RETRY_DELAYS_MS[attempt];
            attempt += 1;
            retryTimer = window.setTimeout(tryLoad, delay);
            return;
          }

          if (isStaleChunkError(err)) {
            try {
              const lastTs = Number(sessionStorage.getItem(CHUNK_RELOAD_KEY) || '0');
              if (!lastTs || Date.now() - lastTs > CHUNK_RELOAD_COOLDOWN_MS) {
                sessionStorage.setItem(CHUNK_RELOAD_KEY, String(Date.now()));
                window.location.reload();
              }
            } catch {}
          }
        });
    };

    tryLoad();

    return () => {
      isCancelled = true;
      if (retryTimer !== undefined) {
        window.clearTimeout(retryTimer);
      }
    };
  }, [bundleName, forceUpdate, module, moduleName, noLoad]);

  return module;
};

export default useModuleLoader;
