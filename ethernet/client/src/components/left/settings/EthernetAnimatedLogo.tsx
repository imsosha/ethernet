import type { FC } from '../../../lib/teact/teact';
import {
  memo,
  useCallback,
  useEffect,
  useRef,
} from '../../../lib/teact/teact';

import buildClassName from '../../../util/buildClassName';

import styles from './EthernetAnimatedLogo.module.scss';

type OwnProps = {
  onClick?: () => void;
  className?: string;
};

type LetterSpring = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  rot: number;
  vrot: number;
  scale: number;
  vscale: number;
};

const WORDMARK_CHARS = 'Ethernet'.split('');
const INFLUENCE_RADIUS = 135;

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

function createInitialSprings(): LetterSpring[] {
  return WORDMARK_CHARS.map(() => ({
    x: 0,
    y: 0,
    vx: 0,
    vy: 0,
    rot: 0,
    vrot: 0,
    scale: 1,
    vscale: 0,
  }));
}

const EthernetAnimatedLogo: FC<OwnProps> = ({ onClick, className }) => {
  const containerRef = useRef<HTMLButtonElement>();
  const wordmarkRef = useRef<HTMLSpanElement>();
  const filterSvgRef = useRef<SVGSVGElement>();

  const pointerRef = useRef({
    x: 0,
    y: 0,
    active: false,
  });
  const isVisibleRef = useRef(true);
  const springsRef = useRef<LetterSpring[]>(createInitialSprings());
  const blurStateRef = useRef({ value: 2.1, velocity: 0 });
  const rafRef = useRef<number | undefined>(undefined);

  const stopLoop = useCallback(() => {
    if (rafRef.current !== undefined) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = undefined;
    }
  }, []);

  const stepPhysics = useCallback((now: number) => {
    const wordmarkEl = wordmarkRef.current;
    if (!wordmarkEl || !isVisibleRef.current || document.hidden) {
      rafRef.current = undefined;
      return;
    }

    const animationsDisabled = document.body.classList.contains('no-animations')
      || document.body.classList.contains('animation-level-0');

    const letterEls = Array.from(wordmarkEl.children) as HTMLElement[];
    const blurEl = filterSvgRef.current?.querySelector('[data-goo-blur="primary"]');

    if (animationsDisabled) {
      letterEls.forEach((el) => {
        el.style.transform = '';
      });
      wordmarkEl.style.filter = 'none';
      rafRef.current = undefined;
      return;
    }

    const t = now * 0.001;
    const springs = springsRef.current;
    const pointer = pointerRef.current;
    const stiffness = 0.14;
    const damping = 0.74;
    let maxProximity = 0;

    letterEls.forEach((el, i) => {
      const s = springs[i];
      if (!s) return;

      // Gentle continuous organic idle wobble even without hover
      let targetX = Math.sin(t * 1.35 + i * 1.25) * 1.85;
      let targetY = Math.cos(t * 1.05 + i * 0.9) * 2.4;
      let targetRot = Math.sin(t * 0.9 + i * 1.45) * 2.1;
      let targetScale = 1 + Math.sin(t * 1.15 + i * 1.1) * 0.022;

      if (pointer.active) {
        const rect = el.getBoundingClientRect();
        // Recover resting center to prevent feedback oscillation
        const restCenterX = rect.left + rect.width / 2 - s.x;
        const restCenterY = rect.top + rect.height / 2 - s.y;
        const dx = pointer.x - restCenterX;
        const dy = pointer.y - restCenterY;
        const dist = Math.hypot(dx, dy);

        if (dist < INFLUENCE_RADIUS) {
          const proximity = Math.pow(1 - dist / INFLUENCE_RADIUS, 1.35);
          if (proximity > maxProximity) {
            maxProximity = proximity;
          }

          // Magnetic pinch + amplified cursor wobble pulls characters into liquid bridges
          targetX += clamp(dx * 0.22 * proximity, -9, 9);
          targetY += clamp(dy * 0.2 * proximity, -7, 7) + Math.sin(t * 7.5 + i * 0.9) * 2.2 * proximity;
          targetRot += clamp((dx / INFLUENCE_RADIUS) * -6.5 * proximity, -7, 7);
          targetScale += 0.075 * proximity;
        }
      }

      s.vx = (s.vx + (targetX - s.x) * stiffness) * damping;
      s.vy = (s.vy + (targetY - s.y) * stiffness) * damping;
      s.vrot = (s.vrot + (targetRot - s.rot) * stiffness) * damping;
      s.vscale = (s.vscale + (targetScale - s.scale) * stiffness) * damping;

      s.x += s.vx;
      s.y += s.vy;
      s.rot += s.vrot;
      s.scale += s.vscale;

      el.style.transform = `translate3d(${s.x.toFixed(2)}px, ${s.y.toFixed(2)}px, 0) rotate(${s.rot.toFixed(2)}deg) scale(${s.scale.toFixed(3)})`;
    });

    const targetBlur = pointer.active ? (2.3 + maxProximity * 2.0) : 2.1;
    const bs = blurStateRef.current;
    bs.velocity = (bs.velocity + (targetBlur - bs.value) * 0.16) * 0.74;
    bs.value = Math.max(1.2, bs.value + bs.velocity);

    if (blurEl) {
      blurEl.setAttribute('stdDeviation', bs.value.toFixed(2));
    }
    if (wordmarkEl.style.filter !== 'url(#eth-wordmark-goo)') {
      wordmarkEl.style.filter = 'url(#eth-wordmark-goo)';
    }

    rafRef.current = requestAnimationFrame(stepPhysics);
  }, []);

  const ensureLoop = useCallback(() => {
    if (!isVisibleRef.current || document.hidden) return;
    if (rafRef.current === undefined) {
      rafRef.current = requestAnimationFrame(stepPhysics);
    }
  }, [stepPhysics]);

  const handlePointerMove = useCallback((e: React.PointerEvent<HTMLButtonElement>) => {
    pointerRef.current.x = e.clientX;
    pointerRef.current.y = e.clientY;
    pointerRef.current.active = true;
    ensureLoop();
  }, [ensureLoop]);

  const handlePointerEnter = useCallback((e: React.PointerEvent<HTMLButtonElement>) => {
    pointerRef.current.x = e.clientX;
    pointerRef.current.y = e.clientY;
    pointerRef.current.active = true;
    ensureLoop();
  }, [ensureLoop]);

  const handlePointerLeave = useCallback(() => {
    pointerRef.current.active = false;
  }, []);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return undefined;

    const observer = new IntersectionObserver((entries) => {
      const entry = entries[0];
      const nextVisible = Boolean(entry?.isIntersecting);
      isVisibleRef.current = nextVisible;
      if (nextVisible && !document.hidden) {
        ensureLoop();
      } else {
        stopLoop();
      }
    }, { threshold: 0.01 });

    observer.observe(container);

    const handleVisibilityChange = () => {
      if (!document.hidden && isVisibleRef.current) {
        ensureLoop();
      } else {
        stopLoop();
      }
    };

    document.addEventListener('visibilitychange', handleVisibilityChange);
    ensureLoop();

    return () => {
      observer.disconnect();
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      stopLoop();
    };
  }, [ensureLoop, stopLoop]);

  return (
    <button
      ref={containerRef}
      type="button"
      className={buildClassName(styles.root, className)}
      onClick={onClick}
      onPointerMove={handlePointerMove}
      onPointerEnter={handlePointerEnter}
      onPointerLeave={handlePointerLeave}
      title="@ethernetgram"
      aria-label="Ethernet v3.0"
    >
      <svg ref={filterSvgRef} className={styles.filterSvg} aria-hidden="true">
        <defs>
          <filter
            id="eth-wordmark-goo"
            x="-25%"
            y="-60%"
            width="150%"
            height="220%"
            color-interpolation-filters="sRGB"
          >
            <feGaussianBlur data-goo-blur="primary" in="SourceGraphic" stdDeviation="2.1" result="blur" />
            <feColorMatrix
              in="blur"
              mode="matrix"
              values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 15 -6"
              result="gooRaw"
            />
            <feGaussianBlur in="gooRaw" stdDeviation="0.55" result="gooSmooth" />
            <feMerge>
              <feMergeNode in="gooSmooth" />
              <feMergeNode in="SourceGraphic" />
            </feMerge>
          </filter>
        </defs>
      </svg>

      <span ref={wordmarkRef} className={styles.wordmarkGoo}>
        {WORDMARK_CHARS.map((char, index) => (
          <span key={index} className={styles.letter}>
            {char}
          </span>
        ))}
      </span>

      <span className={styles.version}>v3.0</span>
    </button>
  );
};

export default memo(EthernetAnimatedLogo);
