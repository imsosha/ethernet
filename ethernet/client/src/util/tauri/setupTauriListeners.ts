import { getActions } from '../../global';

import { DEBUG } from '../../config';
import { MouseButton } from '../browser/windowEnvironment';

type DownloadFinishedEvent = {
  success: boolean;
  url: string;
};

let isSetup = false;
export default function setupTauriListeners() {
  if (isSetup) return;
  isSetup = true;

  // Disable default tauri context menu in production build
  if (!DEBUG) {
    document.addEventListener('contextmenu', (event) => {
      event.preventDefault();
    });
  }

  const eventPromise = import('@tauri-apps/api/event');
  eventPromise.then(({ listen }) => {
    listen<DownloadFinishedEvent>('download-finished', (event) => {
      if (event.payload.success) return;

      getActions().showNotification({
        message: { key: 'NativeDownloadFailed' },
      });
    });
  });

  // Disable Backspace handling as back navigation
  document.addEventListener('keydown', (event: KeyboardEvent) => {
    if (event.key === 'Backspace' || event.code === 'Backspace') {
      const target = event.target as HTMLElement | null;
      const isInputField = target?.tagName === 'INPUT'
        || target?.tagName === 'TEXTAREA'
        || target?.isContentEditable;

      if (!isInputField) {
        event.preventDefault();
      }
    }
  }, true);

  window.open = (url: string | URL | undefined, target?: string, features?: string) => {
    if (url) {
      const urlStr = String(url);
      if (isSafeDownloadOpenUrl(urlStr)) {
        const a = document.createElement('a');
        a.href = urlStr;
        a.download = '';
        a.style.display = 'none';
        document.body.appendChild(a);
        a.click();
        setTimeout(() => {
          try { a.remove(); } catch {}
        }, 30000);
        // eslint-disable-next-line no-null/no-null
        return null;
      }
      openLink(url);
    }
    // eslint-disable-next-line no-null/no-null
    return null;
  };

  function handleClick(event: MouseEvent) {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest<HTMLAnchorElement>('a[href]');

    if (!anchor) return;
    if (anchor.hasAttribute('download')) return;

    if (anchor.target === '_blank'
      || event.ctrlKey
      || event.metaKey
      || event.button === MouseButton.Auxiliary
    ) {
      event.preventDefault();

      const href = anchor.getAttribute('href')!;
      openLink(href);
    }
  }

  document.addEventListener('click', handleClick);
  document.addEventListener('auxclick', handleClick);
}

const SAFE_EXTERNAL_PROTOCOLS = new Set(['http:', 'https:', 'mailto:']);

function isSafeDownloadOpenUrl(rawUrl: string): boolean {
  try {
    const parsed = new URL(rawUrl, window.location.href);
    if (parsed.protocol === 'blob:') {
      return true;
    }
    const isHttp = parsed.protocol === 'http:' || parsed.protocol === 'https:';
    return isHttp && parsed.pathname.includes('/download/');
  } catch {
    return false;
  }
}

async function openLink(url: string | URL) {
  try {
    const raw = String(url).trim();
    if (!raw || raw.startsWith('\\\\') || /[\s\u0000-\u001f]/.test(raw)) return;
    const urlObject = url instanceof URL ? url : new URL(raw, window.location.href);
    if (!SAFE_EXTERNAL_PROTOCOLS.has(urlObject.protocol) && urlObject.origin !== window.location.origin) {
      return;
    }

    const safeUrl = urlObject.toString();
    if (window.tauri?.openNewWindow) {
      await window.tauri.openNewWindow(safeUrl);
      return;
    }
    const core = await import('@tauri-apps/api/core');
    await core.invoke<boolean>('open_new_window_cmd', { url: safeUrl });
  } catch (e) {
    // eslint-disable-next-line no-console
    console.error('Failed to open link:', url, e);
  }
}
