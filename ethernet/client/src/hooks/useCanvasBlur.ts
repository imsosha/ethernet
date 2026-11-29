import { useEffect, useRef } from '../lib/teact/teact';

import fastBlur from '../lib/fastBlur';
import { requestMeasure, requestMutation } from '../lib/fasterdom/fasterdom';
import { IS_CANVAS_FILTER_SUPPORTED } from '../util/browser/windowEnvironment';
import useSyncEffect from './useSyncEffect';

const RADIUS = 2;
const ITERATIONS = 2;

export default function useCanvasBlur(
  dataUri?: string,
  isDisabled = false,
  withRaf?: boolean,
  radius = RADIUS,
  preferredWidth?: number,
  preferredHeight?: number,
) {
  const canvasRef = useRef<HTMLCanvasElement>();
  const isStartedRef = useRef();

  useSyncEffect(() => {
    if (!isDisabled) {
      isStartedRef.current = false;
    }
  }, [dataUri, isDisabled]);

  useEffect(() => {
    const canvas = canvasRef.current;

    if (isDisabled) {
      if (canvas) {
        canvas.width = 0;
        canvas.height = 0;
      }
      return undefined;
    }

    if (!dataUri || !canvas || isStartedRef.current) {
      return undefined;
    }

    isStartedRef.current = true;

    let isCancelled = false;
    const img = new Image();

    const processBlur = () => {
      if (isCancelled) return;
      const width = preferredWidth || img.width;
      const height = preferredHeight || img.height;
      const ctx = canvas.getContext('2d', { alpha: false });
      if (!ctx) return;

      requestMutation(() => {
        if (isCancelled) return;
        canvas.width = width;
        canvas.height = height;

        if (IS_CANVAS_FILTER_SUPPORTED) {
          ctx.filter = `blur(${radius}px)`;
        }

        ctx.drawImage(img, -radius * 2, -radius * 2, width + radius * 4, height + radius * 4);

        if (!IS_CANVAS_FILTER_SUPPORTED) {
          fastBlur(ctx, 0, 0, width, height, radius, ITERATIONS);
        }
      });
    };

    img.onload = () => {
      if (isCancelled) return;
      if (withRaf) {
        requestMeasure(processBlur);
      } else {
        processBlur();
      }
    };

    img.src = dataUri;

    return () => {
      isCancelled = true;
      img.onload = null;
      img.src = '';
    };
  }, [dataUri, isDisabled, preferredHeight, preferredWidth, radius, withRaf]);

  useEffect(() => () => {
    const canvas = canvasRef.current;
    if (canvas) {
      canvas.width = 0;
      canvas.height = 0;
    }
  }, []);

  return canvasRef;
}
