/**
 * Безопасная обработка и рендеринг SVG-иконок для тем и плагинов.
 */

const ALLOWED_SVG_TAGS = new Set([
  'svg', 'g', 'path', 'circle', 'rect', 'line', 'polyline', 'polygon',
  'ellipse', 'defs', 'lineargradient', 'radialgradient', 'stop',
  'clippath', 'mask', 'title', 'desc', 'symbol', 'use',
]);

const ALLOWED_SVG_ATTRS = new Set([
  'id', 'class', 'viewbox', 'width', 'height', 'x', 'y', 'x1', 'y1', 'x2', 'y2',
  'cx', 'cy', 'r', 'rx', 'ry', 'd', 'points', 'fill', 'fill-opacity', 'fill-rule',
  'clip-rule', 'stroke', 'stroke-width', 'stroke-linecap', 'stroke-linejoin',
  'stroke-opacity', 'stroke-dasharray', 'stroke-dashoffset', 'opacity', 'transform',
  'gradientunits', 'gradienttransform', 'offset', 'stop-color', 'stop-opacity',
  'xmlns', 'clip-path', 'mask', 'href', 'xlink:href', 'preserveaspectratio',
]);

const SAFE_RASTER_DATA_URI_RE = /^data:image\/(png|jpeg|jpg|webp|gif);base64,[A-Za-z0-9+/=\s]+$/i;

function isSafeSvgAttrValue(attrName: string, value: string): boolean {
  const lower = value.trim().toLowerCase();
  if (!lower) return true;
  if (lower.includes('javascript:') || lower.includes('vbscript:') || lower.includes('data:text/html')) {
    return false;
  }
  if (attrName === 'href' || attrName === 'xlink:href') {
    return /^#[A-Za-z_][\w-]*$/.test(value.trim());
  }
  if (lower.includes('url(') && !/^url\(\s*#[A-Za-z_][\w-]*\s*\)$/.test(lower)) {
    return false;
  }
  return true;
}

export function sanitizeSvg(raw?: string): string {
  if (!raw || typeof raw !== 'string') return '';
  const trimmed = raw.trim();
  if (!trimmed.startsWith('<svg') && !trimmed.startsWith('data:image/')) {
    return '';
  }

  if (trimmed.toLowerCase().startsWith('data:image/svg+xml')) {
    try {
      const commaIdx = trimmed.indexOf(',');
      if (commaIdx === -1) return '';
      const meta = trimmed.slice(0, commaIdx).toLowerCase();
      const body = trimmed.slice(commaIdx + 1);
      const decoded = meta.includes(';base64')
        ? atob(body.trim())
        : decodeURIComponent(body);
      if (decoded.trim().startsWith('<svg')) {
        return sanitizeSvg(decoded);
      }
    } catch {
      return '';
    }
    return '';
  }

  if (trimmed.toLowerCase().startsWith('data:image/')) {
    if (!SAFE_RASTER_DATA_URI_RE.test(trimmed)) {
      return '';
    }
    const img = document.createElement('img');
    img.src = trimmed;
    img.alt = '';
    img.style.width = '100%';
    img.style.height = '100%';
    img.style.objectFit = 'cover';
    img.style.borderRadius = 'inherit';
    return img.outerHTML;
  }

  if (typeof DOMParser !== 'undefined' && typeof XMLSerializer !== 'undefined') {
    try {
      const doc = new DOMParser().parseFromString(trimmed, 'image/svg+xml');
      if (doc.querySelector('parsererror')) return '';
      const root = doc.documentElement;
      if (!root || root.tagName.toLowerCase() !== 'svg') return '';

      const sanitizeNode = (el: Element) => {
        const tag = el.tagName.toLowerCase();
        if (!ALLOWED_SVG_TAGS.has(tag)) {
          el.remove();
          return;
        }
        for (const attr of Array.from(el.attributes)) {
          const attrLower = attr.name.toLowerCase();
          if (attrLower.startsWith('on') || !ALLOWED_SVG_ATTRS.has(attrLower) || !isSafeSvgAttrValue(attrLower, attr.value)) {
            el.removeAttribute(attr.name);
          }
        }
        for (const child of Array.from(el.children)) {
          sanitizeNode(child);
        }
      };

      sanitizeNode(root);
      if (!root.getAttribute('viewBox') && !root.getAttribute('viewbox')) {
        const w = parseInt(root.getAttribute('width') || '', 10);
        const h = parseInt(root.getAttribute('height') || '', 10);
        root.setAttribute('viewBox', w > 0 && h > 0 ? `0 0 ${w} ${h}` : '0 0 24 24');
      }
      return new XMLSerializer().serializeToString(root);
    } catch {
      return '';
    }
  }

  return '';
}

export function isSvgIcon(icon?: string): boolean {
  if (!icon || typeof icon !== 'string') return false;
  const t = icon.trim();
  return t.startsWith('<svg') || t.startsWith('data:image/');
}

export function formatVersion(ver?: string): string {
  if (!ver) return '';
  const clean = ver.trim().replace(/^[:= ]+/, '').replace(/\s*\*\/.*$/, '').replace(/^[vV]+/, '').trim();
  return clean ? `v${clean}` : '';
}
