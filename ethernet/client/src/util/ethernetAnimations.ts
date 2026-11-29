/**
 * Returns the active Ethernet animation duration in milliseconds based on live mod settings
 * or CSS `--layer-transition`, returning `0` when animations are disabled.
 */
export function getLiveAnimationDurationMs(fallbackMs = 300): number {
  if (typeof window === 'undefined') {
    return fallbackMs;
  }

  const win = window as unknown as {
    __ethernetMod?: {
      animationsDisabled?: boolean;
      animationDuration?: number;
    };
    __hermesMod?: {
      animationsDisabled?: boolean;
      animationDuration?: number;
    };
    __ethernet?: {
      mod?: {
        animationsDisabled?: boolean;
        animationDuration?: number;
      };
    };
  };
  const ethernetMod = win.__ethernetMod || win.__hermesMod || win.__ethernet?.mod;

  if (ethernetMod?.animationsDisabled) {
    return 0;
  }

  if (typeof ethernetMod?.animationDuration === 'number' && Number.isFinite(ethernetMod.animationDuration)) {
    return Math.max(0, ethernetMod.animationDuration);
  }

  if (typeof document !== 'undefined' && document.documentElement) {
    const rawTransition = getComputedStyle(document.documentElement).getPropertyValue('--layer-transition').trim();
    if (rawTransition) {
      const msMatch = rawTransition.match(/(\d+(?:\.\d+)?)\s*ms/i);
      if (msMatch) {
        return Math.max(0, Math.round(Number(msMatch[1])));
      }
      const secMatch = rawTransition.match(/(\d+(?:\.\d+)?)\s*s\b/i);
      if (secMatch) {
        return Math.max(0, Math.round(Number(secMatch[1]) * 1000));
      }
    }
  }

  return fallbackMs;
}

/**
 * Starts a left-column width animation pass that respects live Ethernet animation duration,
 * skipping blocking classes and timers when animations are disabled.
 */
export function startLeftColumnAnimation(beginHeavy?: (duration?: number) => () => void): () => void {
  const duration = getLiveAnimationDurationMs(300);
  if (duration === 0) {
    document.body.classList.remove('is-animating-left-column');
    document.documentElement.classList.remove('is-animating-left-column');
    return () => {};
  }

  document.body.classList.add('is-animating-left-column');
  document.documentElement.classList.add('is-animating-left-column');
  const endHeavy = beginHeavy ? beginHeavy(duration + 20) : undefined;

  const timer = setTimeout(() => {
    document.body.classList.remove('is-animating-left-column');
    document.documentElement.classList.remove('is-animating-left-column');
    endHeavy?.();
  }, duration);

  return () => {
    clearTimeout(timer);
    document.body.classList.remove('is-animating-left-column');
    document.documentElement.classList.remove('is-animating-left-column');
    endHeavy?.();
  };
}

export function isColumnAnimationActive(): boolean {
  if (typeof document === 'undefined') return false;
  const { classList } = document.body;
  return classList.contains('is-resizing-left-column')
    || classList.contains('is-animating-left-column')
    || classList.contains('is-animating-right-column');
}

let rightColumnAnimationTimer: number | undefined;

export function setRightColumnAnimating(isActive: boolean, durationMs = 380): void {
  if (typeof document === 'undefined') return;
  if (rightColumnAnimationTimer) {
    window.clearTimeout(rightColumnAnimationTimer);
    rightColumnAnimationTimer = undefined;
  }

  document.body.classList.toggle('is-animating-right-column', isActive);
  document.documentElement.classList.toggle('is-animating-right-column', isActive);

  if (isActive) {
    rightColumnAnimationTimer = window.setTimeout(() => {
      document.body.classList.remove('is-animating-right-column');
      document.documentElement.classList.remove('is-animating-right-column');
      rightColumnAnimationTimer = undefined;
    }, durationMs);
  }
}
