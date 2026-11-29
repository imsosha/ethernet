import { useEffect, useRef } from '../lib/teact/teact';

import fastBlur from '../lib/fastBlur';
import { imgToCanvas } from '../util/files';
import useForceUpdate from './useForceUpdate';

const RADIUS = 2;
const ITERATIONS = 2;
const MAX_CACHE_SIZE = 250;

const cache = new Map<string, string>();

export default function useBlur(dataUri?: string, isDisabled = false, delay?: number) {
  const blurredRef = useRef<string | undefined>(dataUri ? cache.get(dataUri) : undefined);
  const timeoutRef = useRef<number>();
  const forceUpdate = useForceUpdate();

  if (timeoutRef.current && isDisabled) {
    // eslint-disable-next-line @eslint-react/purity
    clearTimeout(timeoutRef.current);
    timeoutRef.current = undefined;
  }

  useEffect(() => {
    if (!dataUri || blurredRef.current || isDisabled) {
      return undefined;
    }

    let isCancelled = false;
    const img = new Image();

    img.onload = () => {
      if (isCancelled) return;
      const canvas = imgToCanvas(img);
      fastBlur(canvas.getContext('2d'), 0, 0, canvas.width, canvas.height, RADIUS, ITERATIONS);
      const blurredDataUri = canvas.toDataURL();
      canvas.width = 0;
      canvas.height = 0;

      blurredRef.current = blurredDataUri;
      forceUpdate();

      if (cache.has(dataUri)) {
        cache.delete(dataUri);
      } else if (cache.size >= MAX_CACHE_SIZE) {
        const oldestKey = cache.keys().next().value;
        if (oldestKey !== undefined) {
          cache.delete(oldestKey);
        }
      }
      cache.set(dataUri, blurredDataUri);
    };

    if (delay) {
      timeoutRef.current = window.setTimeout(() => {
        timeoutRef.current = undefined;
        if (!isCancelled) {
          img.src = dataUri;
        }
      }, delay);
    } else {
      img.src = dataUri;
    }

    return () => {
      isCancelled = true;
      img.onload = null;
      if (timeoutRef.current) {
        clearTimeout(timeoutRef.current);
        timeoutRef.current = undefined;
      }
    };
  }, [dataUri, delay, forceUpdate, isDisabled]);

  return blurredRef.current;
}
