import { onIdle, throttleWith } from '../../util/schedulers';
import { createSignal } from '../../util/signals';
import { requestMeasure } from '../fasterdom/fasterdom';

import { getLiveAnimationDurationMs } from '../../util/ethernetAnimations';

const AUTO_END_TIMEOUT = 1000;

function getDefaultHeavyAnimationTimeout() {
  const duration = getLiveAnimationDurationMs(350);
  if (duration === 0) return 0;
  return Math.min(AUTO_END_TIMEOUT, Math.max(80, duration + 50));
}

let counter = 0;
let counterBlocking = 0;

const [getIsAnimating, setIsAnimating] = createSignal(false);
const [getIsBlockingAnimating, setIsBlockingAnimating] = createSignal(false);

export const getIsHeavyAnimating = getIsAnimating;
export { getIsBlockingAnimating };

export function beginHeavyAnimation(duration = getDefaultHeavyAnimationTimeout(), isBlocking = false) {
  counter++;

  if (counter === 1) {
    setIsAnimating(true);
  }

  if (isBlocking) {
    counterBlocking++;

    if (counterBlocking === 1) {
      setIsBlockingAnimating(true);
    }
  }

  const timeout = window.setTimeout(onEnd, duration);

  let hasEnded = false;

  function onEnd() {
    if (hasEnded) return;
    hasEnded = true;

    clearTimeout(timeout);

    counter--;

    if (counter === 0) {
      setIsAnimating(false);
    }

    if (isBlocking) {
      counterBlocking--;

      if (counterBlocking === 0) {
        setIsBlockingAnimating(false);
      }
    }
  }

  return onEnd;
}

export function onFullyIdle(cb: NoneToVoidFunction) {
  onIdle(() => {
    if (getIsAnimating()) {
      requestMeasure(() => {
        onFullyIdle(cb);
      });
    } else {
      cb();
    }
  });
}

export function throttleWithFullyIdle<F extends AnyToVoidFunction>(fn: F) {
  return throttleWith(onFullyIdle, fn);
}
