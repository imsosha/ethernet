import { isSafeExternalIframeUrl } from './browser/iframe';

const TYPE_HTML = 'text/html';
const CANONICAL_LINK_SELECTOR = 'link[rel~="canonical" i]';

export function extractInstantViewEmbedUrl(html: string) {
  try {
    const parser = new DOMParser();
    const parsedDocument = parser.parseFromString(html, TYPE_HTML);
    const canonicalLink = parsedDocument.querySelector<HTMLLinkElement>(CANONICAL_LINK_SELECTOR);
    const href = canonicalLink?.getAttribute('href')?.trim();

    return href ? normalizeEmbedUrl(href) : undefined;
  } catch (err) {
    return undefined;
  }
}

function normalizeEmbedUrl(href: string) {
  try {
    if (!isSafeExternalIframeUrl(href)) {
      return undefined;
    }
    return new URL(href).href;
  } catch (err) {
    return undefined;
  }
}
