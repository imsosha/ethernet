export const IFRAME_SANDBOX_ATTRIBUTES = [
  'allow-scripts',
  'allow-popups',
  'allow-forms',
  'allow-modals',
  'allow-same-origin',
  'allow-storage-access-by-user-activation',
].join(' ');

export const EMBED_ALLOW_ATTRIBUTES = '';
export const IFRAME_ALLOW_ATTRIBUTES = '';

function isPrivateOrLocalHostname(hostname: string): boolean {
  const host = hostname.trim().toLowerCase().replace(/^\[|\]$/g, '');
  if (!host) return true;
  if (
    host === 'localhost'
    || host.endsWith('.localhost')
    || host.endsWith('.local')
    || host === '0.0.0.0'
    || host === '::1'
    || host === '::'
    || /^127\./.test(host)
    || /^10\./.test(host)
    || /^169\.254\./.test(host)
    || /^192\.168\./.test(host)
    || /^172\.(1[6-9]|2\d|3[01])\./.test(host)
    || /^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(host)
    || /^fe[89ab][0-9a-f]:/i.test(host)
    || /^f[cd][0-9a-f]{2}:/i.test(host)
    || /^0x[0-9a-f]+$/i.test(host)
    || /^\d+$/.test(host)
    || (!host.includes('.') && !host.includes(':'))
  ) {
    return true;
  }
  return false;
}

export function isSafeExternalIframeUrl(url: string | undefined): url is string {
  if (!url || typeof url !== 'string') return false;
  try {
    const parsed = new URL(url.trim());
    return parsed.protocol === 'https:' && !isPrivateOrLocalHostname(parsed.hostname);
  } catch {
    return false;
  }
}

export function isSafeExternalLinkUrl(url: string | undefined): url is string {
  if (!url || typeof url !== 'string') return false;
  try {
    const parsed = new URL(url.trim());
    const isHttp = parsed.protocol === 'https:' || parsed.protocol === 'http:';
    return isHttp && !isPrivateOrLocalHostname(parsed.hostname);
  } catch {
    return false;
  }
}

export function getSafeOrigin(url: string | undefined): string | undefined {
  if (!url || typeof url !== 'string') return undefined;
  try {
    const origin = new URL(url.trim()).origin;
    return origin && origin !== 'null' ? origin : undefined;
  } catch {
    return undefined;
  }
}

export function isSafeTelegramPath(pathFull: unknown): pathFull is string {
  if (typeof pathFull !== 'string') return false;
  const trimmed = pathFull.trim();
  if (
    !trimmed.startsWith('/')
    || trimmed.startsWith('//')
    || /^\/[\\/]/.test(trimmed)
    || /[\r\n\u0000]/.test(trimmed)
  ) {
    return false;
  }
  try {
    return new URL(`https://t.me${trimmed}`).hostname === 't.me';
  } catch {
    return false;
  }
}

export function sanitizeDownloadFileName(name: string): string {
  const cleaned = String(name || '')
    .replace(/[\u0000-\u001F\u007F\u200E\u200F\u202A-\u202E\u2066-\u2069]/g, '')
    .replace(/[/\\<>:"|?*]+/g, '_')
    .trim()
    .replace(/^\.+$/, '');
  return cleaned || 'download';
}

export function isMessageFromIframe(event: MessageEvent, iframe?: HTMLIFrameElement, expectedOrigin?: string) {
  return Boolean(
    iframe?.contentWindow
    && event.source === iframe.contentWindow
    && (expectedOrigin === undefined || event.origin === expectedOrigin),
  );
}
