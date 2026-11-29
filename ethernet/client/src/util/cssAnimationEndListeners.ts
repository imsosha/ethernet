// Sometimes event is fired earlier than animation completes
import { getLiveAnimationDurationMs } from './ethernetAnimations';

function getAnimationEndDelay() {
  return getLiveAnimationDurationMs(300) <= 150 ? 0 : 16;
}

export function waitForTransitionEnd(
  node: Node, handler: NoneToVoidFunction, propertyName?: string, fallbackMs?: number,
) {
  return waitForEndEvent('transitionend', node, handler, propertyName, fallbackMs);
}

export function waitForAnimationEnd(
  node: Node, handler: NoneToVoidFunction, animationName?: string, fallbackMs?: number,
) {
  return waitForEndEvent('animationend', node, handler, animationName, fallbackMs);
}

function waitForEndEvent(
  eventType: 'transitionend' | 'animationend',
  node: Node,
  handler: NoneToVoidFunction,
  detailedName?: string,
  fallbackMs?: number,
) {
  let isHandled = false;

  function cleanup() {
    node.removeEventListener(eventType, handleAnimationEnd);
  }

  function handleAnimationEnd(e: TransitionEvent | AnimationEvent | Event) {
    if (isHandled || e.target !== e.currentTarget) {
      return;
    }

    if (detailedName && (
      (e instanceof TransitionEvent && e.propertyName !== detailedName)
      || (e instanceof AnimationEvent && e.animationName !== detailedName)
    )) {
      return;
    }

    isHandled = true;

    cleanup();

    const delay = getAnimationEndDelay();
    if (delay === 0) {
      handler();
    } else {
      setTimeout(() => {
        handler();
      }, delay);
    }
  }

  node.addEventListener(eventType, handleAnimationEnd);

  if (fallbackMs) {
    setTimeout(() => {
      if (isHandled) return;

      cleanup();

      handler();
    }, fallbackMs);
  }

  return cleanup;
}
