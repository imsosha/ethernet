import { useLayoutEffect } from '../lib/teact/teact';

import useLastCallback from './useLastCallback';

export const RIGHT_COLUMN_WIDTH_STORAGE_KEY = 'ethernet_right_column_width';
export const DEFAULT_RIGHT_COLUMN_WIDTH = 460;
export const MIN_RIGHT_COLUMN_WIDTH = 300;
export const MAX_RIGHT_COLUMN_WIDTH = 720;
const MIN_MIDDLE_COLUMN_WIDTH = 380;

export function clampRightColumnWidth(width: number): number {
  if (typeof window === 'undefined') {
    return Math.min(MAX_RIGHT_COLUMN_WIDTH, Math.max(MIN_RIGHT_COLUMN_WIDTH, Math.round(width)));
  }

  const leftCol = document.getElementById('LeftColumn');
  const foldersSidebar = document.getElementById('FoldersSidebar');
  const leftWidth = leftCol ? leftCol.offsetWidth : 280;
  const foldersWidth = foldersSidebar ? foldersSidebar.offsetWidth : 0;
  const availableMax = window.innerWidth - leftWidth - foldersWidth - MIN_MIDDLE_COLUMN_WIDTH;
  const upperBound = Math.max(MIN_RIGHT_COLUMN_WIDTH, Math.min(MAX_RIGHT_COLUMN_WIDTH, availableMax));

  return Math.min(upperBound, Math.max(MIN_RIGHT_COLUMN_WIDTH, Math.round(width)));
}

export function applyRightColumnWidthToDom(width: number): void {
  if (typeof document === 'undefined') return;
  const widthPx = `${Math.round(width)}px`;
  document.documentElement.style.setProperty('--custom-right-column-width', widthPx, 'important');
  document.documentElement.style.setProperty('--right-column-content-width', widthPx, 'important');
  const mainEl = document.getElementById('Main');
  const middleEl = document.getElementById('MiddleColumn');
  const rightEl = document.getElementById('RightColumn');
  if (mainEl) mainEl.style.setProperty('--custom-right-column-width', widthPx, 'important');
  if (middleEl) middleEl.style.setProperty('--custom-right-column-width', widthPx, 'important');
  if (rightEl) {
    rightEl.style.setProperty('--custom-right-column-width', widthPx, 'important');
    rightEl.style.setProperty('--right-column-content-width', widthPx, 'important');
  }
}

export function useRightColumnResize() {
  useLayoutEffect(() => {
    try {
      const saved = parseInt(localStorage.getItem(RIGHT_COLUMN_WIDTH_STORAGE_KEY) || '', 10);
      if (Number.isFinite(saved) && saved >= MIN_RIGHT_COLUMN_WIDTH) {
        applyRightColumnWidthToDom(clampRightColumnWidth(saved));
      }
    } catch {
      // Ignore storage errors
    }
  }, []);

  const initResize = useLastCallback((e: React.MouseEvent<HTMLElement, MouseEvent>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();

    const isLeftAnchored = document.documentElement.getAttribute('data-profile-position') === 'left';
    const startX = e.clientX;
    const rightCol = document.getElementById('RightColumn');
    const symbolSidebar = document.querySelector<HTMLElement>('.SymbolMenu.symbol-sidebar');
    const targetEl = (symbolSidebar && symbolSidebar.offsetWidth > 0) ? symbolSidebar : rightCol;

    const cssWidth = parseInt(
      getComputedStyle(document.documentElement).getPropertyValue('--custom-right-column-width'),
      10,
    );
    const startWidth = (targetEl && targetEl.offsetWidth >= MIN_RIGHT_COLUMN_WIDTH)
      ? targetEl.offsetWidth
      : (Number.isFinite(cssWidth) && cssWidth >= MIN_RIGHT_COLUMN_WIDTH ? cssWidth : DEFAULT_RIGHT_COLUMN_WIDTH);

    let latestMouseX = startX;
    let latestWidth = clampRightColumnWidth(startWidth);
    let rafId = 0;

    document.body.classList.add('cursor-ew-resize', 'is-resizing-right-column');
    document.documentElement.classList.add('is-resizing-right-column');

    const updateFrame = () => {
      rafId = 0;
      const delta = isLeftAnchored ? (latestMouseX - startX) : (startX - latestMouseX);
      latestWidth = clampRightColumnWidth(startWidth + delta);
      applyRightColumnWidthToDom(latestWidth);
    };

    const handleMouseMove = (moveEvent: MouseEvent) => {
      latestMouseX = moveEvent.clientX;
      if (!rafId) {
        rafId = requestAnimationFrame(updateFrame);
      }
    };

    const stopDrag = () => {
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
      window.removeEventListener('mousemove', handleMouseMove, true);
      window.removeEventListener('mouseup', stopDrag, true);
      window.removeEventListener('blur', stopDrag, true);

      document.body.classList.remove('cursor-ew-resize', 'is-resizing-right-column');
      document.documentElement.classList.remove('is-resizing-right-column');

      applyRightColumnWidthToDom(latestWidth);
      try {
        localStorage.setItem(RIGHT_COLUMN_WIDTH_STORAGE_KEY, String(Math.round(latestWidth)));
      } catch {
        // Ignore storage errors
      }
    };

    window.addEventListener('mousemove', handleMouseMove, true);
    window.addEventListener('mouseup', stopDrag, true);
    window.addEventListener('blur', stopDrag, true);
  });

  const resetResize = useLastCallback((e: React.MouseEvent<HTMLElement, MouseEvent>) => {
    e.preventDefault();
    e.stopPropagation();
    try {
      localStorage.removeItem(RIGHT_COLUMN_WIDTH_STORAGE_KEY);
    } catch {
      // Ignore storage errors
    }
    applyRightColumnWidthToDom(DEFAULT_RIGHT_COLUMN_WIDTH);
  });

  return { initResize, resetResize };
}
