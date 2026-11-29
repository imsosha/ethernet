import type { ElementRef } from '../../../lib/teact/teact';
import { useEffect, useRef, useSignal } from '../../../lib/teact/teact';

import useLastCallback from '../../../hooks/useLastCallback';
import useResizeObserver from '../../../hooks/useResizeObserver';
import { isColumnAnimationActive } from '../../../util/ethernetAnimations';

export default function useContainerHeight(containerRef: ElementRef<HTMLDivElement>, isComposerVisible: boolean) {
  const [getContainerHeight, setContainerHeight] = useSignal<number | undefined>();
  const animRetryTimerRef = useRef<number>();

  useEffect(() => () => {
    if (animRetryTimerRef.current) {
      window.clearTimeout(animRetryTimerRef.current);
      animRetryTimerRef.current = undefined;
    }
  }, []);

  // Container resize observer (caused by Composer reply/webpage panels)
  const handleResize = useLastCallback((entry?: ResizeObserverEntry) => {
    if (isColumnAnimationActive()) {
      if (animRetryTimerRef.current) {
        window.clearTimeout(animRetryTimerRef.current);
      }
      animRetryTimerRef.current = window.setTimeout(() => {
        animRetryTimerRef.current = undefined;
        handleResize();
      }, 90);
      return;
    }

    const height = entry ? entry.contentRect.height : containerRef.current?.clientHeight;
    if (height !== undefined) {
      setContainerHeight(height);
    }
  });

  useResizeObserver(containerRef, handleResize);

  useEffect(() => {
    const currentNormalHeight = Number(containerRef.current!.dataset.normalHeight) || 0;
    const containerHeight = getContainerHeight();

    if (containerHeight && containerHeight > currentNormalHeight && isComposerVisible) {
      containerRef.current!.dataset.normalHeight = String(containerHeight);
    }
  }, [isComposerVisible, containerRef, getContainerHeight]);

  const prevContainerHeightRef = useRef<number>();

  return [getContainerHeight, prevContainerHeightRef] as const;
}
