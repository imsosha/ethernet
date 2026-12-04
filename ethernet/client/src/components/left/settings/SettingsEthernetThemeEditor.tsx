import type { FC } from '../../../lib/teact/teact';
import { memo, useEffect, useRef, useState } from '../../../lib/teact/teact';
import { getActions } from '../../../global';

import type { EthernetMod, EthernetRadii } from '../../../types/ethernet';
import { SettingsScreens } from '../../../types';

import buildClassName from '../../../util/buildClassName';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';
import { getEthernetString } from '../../../util/ethernetLang';

import Button from '../../ui/Button';
import Checkbox from '../../ui/Checkbox';
import Icon from '../../common/icons/Icon';
import RangeSlider from '../../ui/RangeSlider';
import Island, { IslandTitle } from '../../gili/layout/Island';
import ListItem from '../../ui/ListItem';
import { modToCss, cssToMod } from '../../../util/ethernetThemeUtils';
import ThemeCssEditorModal from './ThemeCssEditorModal';

import './SettingsEthernetThemeEditor.scss';

export type { EthernetMod, EthernetRadii };

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

const COLOR_VARS: { key: string; langKey: string }[] = [
  { key: '--color-background', langKey: 'EthernetColorBackground' },
  { key: '--color-background-secondary', langKey: 'EthernetColorBackgroundSecondary' },
  { key: '--color-text', langKey: 'EthernetColorText' },
  { key: '--color-links', langKey: 'EthernetColorLinks' },
  { key: '--color-text-secondary', langKey: 'EthernetColorTextSecondary' },
  { key: '--color-primary', langKey: 'EthernetColorPrimary' },
  { key: '--color-send-button', langKey: 'EthernetColorSendButton' },
  { key: '--color-icon-buttons', langKey: 'EthernetColorIconButtons' },
  { key: '--color-text-meta-colored', langKey: 'EthernetColorTextMetaColored' },
  { key: '--color-background-own', langKey: 'EthernetColorBackgroundOwn' },
  { key: '--color-chat-active', langKey: 'EthernetColorChatActive' },
];

export const ETH_DEFAULT_COLORS: Record<string, string> = {
  '--color-active': '#ff65a9',
  '--color-active-darker': 'color-mix(in srgb, #ff65a9 80%, black)',
  '--color-background': '#181818',
  '--color-background-compact-menu': 'color-mix(in srgb, #1e1e1e 92%, transparent)',
  '--color-background-compact-menu-hover': 'var(--color-interactive-hover)',
  '--color-background-own': '#212021',
  '--color-background-secondary': '#1d1d1d',
  '--color-background-secondary-accent': '#292c33',
  '--color-background-selected': '#2a2e37',
  '--color-background-sidebar': '#121212',
  '--color-borders': '#2a2d34',
  '--color-chat-active': '#262627',
  '--color-chat-hover': 'rgba(255, 255, 255, 0.08)',
  '--color-default-shadow': 'rgba(0, 0, 0, 0.45)',
  '--color-dividers': '#24272e',
  '--color-icon-buttons': '#ffffff',
  '--color-interactive-active': '#ff65a9',
  '--color-interactive-hover': 'rgba(255, 255, 255, 0.08)',
  '--color-item-hover': 'rgba(255, 255, 255, 0.08)',
  '--color-light-shadow': 'rgba(0, 0, 0, 0.25)',
  '--color-links': '#e2e2e2',
  '--color-message-meta-own': '#cccccc',
  '--color-primary': '#e65c98',
  '--color-primary-opacity': 'color-mix(in srgb, #ff65a9 15%, transparent)',
  '--color-primary-opacity-hover': 'color-mix(in srgb, #ff65a9 25%, transparent)',
  '--color-primary-rgb': '255, 101, 169',
  '--color-primary-shade': 'color-mix(in srgb, #ff65a9 88%, black)',
  '--color-primary-shade-darker': 'color-mix(in srgb, #ff65a9 80%, black)',
  '--color-primary-shade-rgb': '224, 89, 149',
  '--color-primary-tint': 'color-mix(in srgb, #ff65a9 12%, transparent)',
  '--color-send-button': '#bcbcbc',
  '--color-text': '#e7e7e7',
  '--color-text-meta-colored': '#cccccc',
  '--color-text-secondary': '#b8b8b8',
};

const DEFAULT_MOD: EthernetMod = {
  colors: { ...ETH_DEFAULT_COLORS },
  radii: {
    ui: 16,
    topbar: 24,
    foldersSidebar: 24,
    messages: 16,
    input: 24,
    buttons: 12,
    avatars: 50,
  },
  blurStrength: 20,
  blurGlare: 40,
  blurRefraction: 60,
  blurTargets: { sidebar: true, header: false, bubbles: true, menus: false },
  animationDuration: 90,
  animationCurve: '0.03, 0.97, 0.19, 0.99',
  animationsDisabled: false,
  chatWidth: 'wide',
  messageAlignOwn: 'left',
  messageAlignOther: 'left',
  profileOpenMode: 'shift',
  mediaMessageWidth: 'standard',
};

// --- Вспомогательные функции для цвета ---
function hexToRgb(hex?: string): [number, number, number] {
  if (!hex || !hex.startsWith('#')) return [0, 0, 0];
  const clean = hex.replace('#', '');
  const full = clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean;
  return [
    parseInt(full.slice(0, 2), 16) || 0,
    parseInt(full.slice(2, 4), 16) || 0,
    parseInt(full.slice(4, 6), 16) || 0,
  ];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (n: number) => Math.round(Math.min(255, Math.max(0, n))).toString(16).padStart(2, '0');
  return `#${clamp(r)}${clamp(g)}${clamp(b)}`;
}

function rgbToHsv(r: number, g: number, b: number, prevHue = 0): [number, number, number] {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = prevHue;
  const s = max === 0 ? 0 : d / max;
  const v = max;

  if (d > 0.05 && s > 0.08 && v > 0.08) {
    switch (max) {
      case r: h = (g - b) / d + (g < b ? 6 : 0); break;
      case g: h = (b - r) / d + 2; break;
      case b: h = (r - g) / d + 4; break;
      default: break;
    }
    h = Math.round(h * 60);
    h = ((h % 360) + 360) % 360;
  }
  return [h, s, v];
}

function hsvToRgb(h: number, s: number, v: number): [number, number, number] {
  const hNorm = ((h % 360) + 360) % 360;
  const i = Math.floor(hNorm / 60);
  const f = (hNorm / 60) - i;
  const p = v * (1 - s);
  const q = v * (1 - f * s);
  const t = v * (1 - (1 - f) * s);
  let r = 0;
  let g = 0;
  let b = 0;

  switch (i) {
    case 0: r = v; g = t; b = p; break;
    case 1: r = q; g = v; b = p; break;
    case 2: r = p; g = v; b = t; break;
    case 3: r = p; g = q; b = v; break;
    case 4: r = t; g = p; b = v; break;
    case 5: r = v; g = p; b = q; break;
    default: break;
  }
  return [Math.round(r * 255), Math.round(g * 255), Math.round(b * 255)];
}

function getComputedColorHex(key: string, fallback = '#212121', depth = 0): string {
  if (typeof window === 'undefined' || depth > 5) return fallback;
  const raw = getComputedStyle(document.documentElement).getPropertyValue(key).trim();
  if (!raw) return fallback;
  const varMatch = raw.match(/^var\((--[^,\s)]+)/);
  if (varMatch) {
    return getComputedColorHex(varMatch[1], fallback, depth + 1);
  }
  if (/^#[0-9a-fA-F]{6}$/.test(raw)) return raw;
  if (/^#[0-9a-fA-F]{3}$/.test(raw)) {
    return `#${raw[1]}${raw[1]}${raw[2]}${raw[2]}${raw[3]}${raw[3]}`;
  }
  const match = raw.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
  if (match) {
    const r = parseInt(match[1], 10).toString(16).padStart(2, '0');
    const g = parseInt(match[2], 10).toString(16).padStart(2, '0');
    const b = parseInt(match[3], 10).toString(16).padStart(2, '0');
    return `#${r}${g}${b}`;
  }
  return fallback;
}

// Сворачивающаяся секция-аккордеон
const Section: FC<{ title: string; children: any; defaultOpen?: boolean }> = ({
  title, children, defaultOpen,
}) => {
  const [isOpen, setIsOpen] = useState(Boolean(defaultOpen));

  return (
    <div className="theme-editor-section">
      <button
        type="button"
        className="theme-editor-section-header"
        onClick={() => setIsOpen(!isOpen)}
      >
        <span className={`chevron ${isOpen ? 'open' : ''}`}>›</span>
        {title}
      </button>
      {isOpen && <div className="theme-editor-section-body">{children}</div>}
    </div>
  );
};

// --- Кастомный интерактивный RGB / HSV Color Picker с защитой от сброса оттенка ---
const CustomColorPicker: FC<{
  hex: string;
  liveKey?: string;
  onChange: (hex: string) => void;
}> = ({ hex, liveKey, onChange }) => {
  const lang = useLang();
  const [colorMode, setColorMode] = useState<'rgb' | 'hsv'>('rgb');
  const [rgb, setRgb] = useState<[number, number, number]>(() => hexToRgb(hex));
  const [hsv, setHsv] = useState<[number, number, number]>(() => {
    const [r, g, b] = hexToRgb(hex);
    return rgbToHsv(r, g, b, 210);
  });
  const [hexInputText, setHexInputText] = useState<string | null>(null);

  const isDraggingRef = useRef(false);
  const hsvRef = useRef(hsv);
  hsvRef.current = hsv;
  const persistentHueRef = useRef(hsv[0]);
  const lastEmittedHexRef = useRef<string | null>(null);
  const rafIdRef = useRef<number | null>(null);
  const commitTimeoutRef = useRef<any>(null);

  const satValRef = useRef<HTMLDivElement>();
  const satValHandleRef = useRef<HTMLDivElement>();

  useEffect(() => {
    if (isDraggingRef.current) return;
    if (lastEmittedHexRef.current && hex.toLowerCase() === lastEmittedHexRef.current) {
      return;
    }
    const curRgb = hexToRgb(hex);
    setRgb(curRgb);
    const prevHue = persistentHueRef.current;
    const curHsv = rgbToHsv(curRgb[0], curRgb[1], curRgb[2], prevHue);
    if (curHsv[1] > 0.05 && curHsv[2] > 0.05) {
      persistentHueRef.current = curHsv[0];
    } else {
      curHsv[0] = persistentHueRef.current;
    }
    setHsv(curHsv);
    hsvRef.current = curHsv;
  }, [hex]);

  const applyLiveColorToDom = useLastCallback((newHex: string, updateLiveStyle = false) => {
    if (!liveKey) return;
    document.documentElement.style.setProperty(liveKey, newHex, 'important');
    if (liveKey === '--color-background') {
      document.documentElement.style.setProperty('--theme-background-color', newHex, 'important');
      if (document.body) document.body.style.setProperty('--theme-background-color', newHex, 'important');
    }
    if (liveKey === '--color-primary' && /^#[0-9a-fA-F]{6}$/.test(newHex)) {
      const r = parseInt(newHex.slice(1, 3), 16);
      const g = parseInt(newHex.slice(3, 5), 16);
      const b = parseInt(newHex.slice(5, 7), 16);
      document.documentElement.style.setProperty('--color-primary-rgb', `${r}, ${g}, ${b}`, 'important');
      document.documentElement.style.setProperty('--color-primary-shade', `color-mix(in srgb, ${newHex} 88%, black)`, 'important');
      document.documentElement.style.setProperty('--color-primary-shade-darker', `color-mix(in srgb, ${newHex} 80%, black)`, 'important');
      document.documentElement.style.setProperty('--color-primary-shade-rgb', `${Math.round(r * 0.88)}, ${Math.round(g * 0.88)}, ${Math.round(b * 0.88)}`, 'important');
      document.documentElement.style.setProperty('--color-primary-tint', `color-mix(in srgb, ${newHex} 12%, transparent)`, 'important');
      document.documentElement.style.setProperty('--color-primary-opacity', `color-mix(in srgb, ${newHex} 15%, transparent)`, 'important');
      document.documentElement.style.setProperty('--color-primary-opacity-hover', `color-mix(in srgb, ${newHex} 25%, transparent)`, 'important');
      document.documentElement.style.setProperty('--color-active', newHex, 'important');
      document.documentElement.style.setProperty('--color-active-darker', `color-mix(in srgb, ${newHex} 80%, black)`, 'important');
      document.documentElement.style.setProperty('--accent-color', newHex, 'important');
      document.documentElement.style.setProperty('--accent-background-color', `color-mix(in srgb, ${newHex} 15%, transparent)`, 'important');
      document.documentElement.style.setProperty('--accent-background-active-color', `color-mix(in srgb, ${newHex} 25%, transparent)`, 'important');
      document.documentElement.style.setProperty('--color-interactive-active', newHex, 'important');
    }
    if (updateLiveStyle) {
      let liveStyle = document.getElementById('ethernet-live-color-override') as HTMLStyleElement | null;
      if (!liveStyle) {
        liveStyle = document.createElement('style');
        liveStyle.id = 'ethernet-live-color-override';
        document.head.appendChild(liveStyle);
      } else if (document.head.lastElementChild !== liveStyle) {
        document.head.appendChild(liveStyle);
      }
      let extraRules = '';
      if (liveKey === '--color-background') {
        extraRules += `--theme-background-color: ${newHex} !important;\n`;
      }
      if (liveKey === '--color-primary' && /^#[0-9a-fA-F]{6}$/.test(newHex)) {
        const r = parseInt(newHex.slice(1, 3), 16);
        const g = parseInt(newHex.slice(3, 5), 16);
        const b = parseInt(newHex.slice(5, 7), 16);
        extraRules += `--color-primary-rgb: ${r}, ${g}, ${b} !important;\n`
          + `--color-active: ${newHex} !important;\n`
          + `--accent-color: ${newHex} !important;\n`
          + `--color-interactive-active: ${newHex} !important;\n`;
      }
      liveStyle.textContent = `
        :root, html, body, #root, #Main, .theme-dark, .theme-light, .component-theme-dark, .component-theme-light, [class*="component-theme-"], #LeftColumn, #MiddleColumn, #RightColumn, #FoldersSidebar, #Settings, .settings-content {
          ${liveKey}: ${newHex} !important;
          ${extraRules}
        }
      `;
    }
  });

  const notifyChange = useLastCallback((newHex: string, immediate = false) => {
    lastEmittedHexRef.current = newHex.toLowerCase();
    if (rafIdRef.current) cancelAnimationFrame(rafIdRef.current);
    rafIdRef.current = requestAnimationFrame(() => {
      applyLiveColorToDom(newHex, immediate);
    });

    if (immediate) {
      if (commitTimeoutRef.current) clearTimeout(commitTimeoutRef.current);
      onChange(newHex);
    } else {
      if (commitTimeoutRef.current) clearTimeout(commitTimeoutRef.current);
      commitTimeoutRef.current = setTimeout(() => {
        onChange(newHex);
      }, 120);
    }
  });

  const updateFromHsv = useLastCallback((h: number, s: number, v: number, immediate = false) => {
    h = ((h % 360) + 360) % 360;
    s = Math.max(0, Math.min(1, s));
    v = Math.max(0, Math.min(1, v));
    persistentHueRef.current = h;
    const [newR, newG, newB] = hsvToRgb(h, s, v);
    const newHex = rgbToHex(newR, newG, newB);
    setHsv([h, s, v]);
    hsvRef.current = [h, s, v];
    setRgb([newR, newG, newB]);
    notifyChange(newHex, immediate);
  });

  const updateFromRgb = useLastCallback((r: number, g: number, b: number, immediate = false) => {
    r = Math.max(0, Math.min(255, Math.round(r)));
    g = Math.max(0, Math.min(255, Math.round(g)));
    b = Math.max(0, Math.min(255, Math.round(b)));
    const newHex = rgbToHex(r, g, b);
    const prevHue = persistentHueRef.current;
    const newHsv = rgbToHsv(r, g, b, prevHue);
    if (newHsv[1] > 0.08 && newHsv[2] > 0.08) {
      persistentHueRef.current = newHsv[0];
    } else {
      newHsv[0] = persistentHueRef.current;
    }
    setRgb([r, g, b]);
    setHsv(newHsv);
    hsvRef.current = newHsv;
    notifyChange(newHex, immediate);
  });

  const handleSatValPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    isDraggingRef.current = true;

    const updateCoord = (clientX: number, clientY: number) => {
      if (!satValRef.current) return;
      const rect = satValRef.current.getBoundingClientRect();
      const s = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
      const v = Math.max(0, Math.min(1, 1 - (clientY - rect.top) / rect.height));
      const curHue = hsvRef.current[0];
      hsvRef.current = [curHue, s, v];
      const [curR, curG, curB] = hsvToRgb(curHue, s, v);
      const newHex = rgbToHex(curR, curG, curB);
      if (satValHandleRef.current) {
        satValHandleRef.current.style.left = `${s * 100}%`;
        satValHandleRef.current.style.top = `${(1 - v) * 100}%`;
        satValHandleRef.current.style.backgroundColor = newHex;
      }
      applyLiveColorToDom(newHex);
    };

    updateCoord(e.clientX, e.clientY);

    const onPointerMove = (moveEvt: PointerEvent) => {
      if (rafIdRef.current) cancelAnimationFrame(rafIdRef.current);
      rafIdRef.current = requestAnimationFrame(() => {
        updateCoord(moveEvt.clientX, moveEvt.clientY);
      });
    };

    const onPointerUp = () => {
      isDraggingRef.current = false;
      if (rafIdRef.current) {
        cancelAnimationFrame(rafIdRef.current);
        rafIdRef.current = null;
      }
      const [curH, curS, curV] = hsvRef.current;
      const [curR, curG, curB] = hsvToRgb(curH, curS, curV);
      const newHex = rgbToHex(curR, curG, curB);
      setHsv([curH, curS, curV]);
      setRgb([curR, curG, curB]);
      notifyChange(newHex, true);
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerUp);
    };

    window.addEventListener('pointermove', onPointerMove, { passive: true });
    window.addEventListener('pointerup', onPointerUp, { once: true });
    window.addEventListener('pointercancel', onPointerUp, { once: true });
  };

  const handleEyedropper = async () => {
    if (window.EyeDropper) {
      try {
        const eyeDropper = new window.EyeDropper();
        const result = await eyeDropper.open();
        if (result?.sRGBHex) {
          const [newR, newG, newB] = hexToRgb(result.sRGBHex);
          updateFromRgb(newR, newG, newB);
        }
      } catch { }
    }
  };

  const [h, s, v] = hsv;
  const [r, g, b] = rgb;
  const sPercent = Math.round(s * 100);
  const vPercent = Math.round(v * 100);

  return (
    <div className="custom-color-picker">
      {/* 2D поле Saturation / Value */}
      <div
        ref={satValRef}
        className="sat-val-box"
        style={`background-color: hsl(${h}, 100%, 50%)`}
        onPointerDown={handleSatValPointerDown}
      >
        <div className="sat-val-white" />
        <div className="sat-val-black" />
        <div
          ref={satValHandleRef}
          className="sat-val-handle"
          style={`left: ${s * 100}%; top: ${(1 - v) * 100}%; background-color: ${hex};`}
        />
      </div>

      {/* Hue Slider + Eyedropper + Inline HEX Field */}
      <div className="hue-bar-row">
        <input
          type="range"
          className="hue-range"
          min="0"
          max="360"
          value={Math.round(h)}
          onChange={(e) => updateFromHsv(Number(e.currentTarget.value), s, v)}
        />
        {typeof window !== 'undefined' && 'EyeDropper' in window && (
          <button
            type="button"
            className="eyedropper-button"
            onClick={handleEyedropper}
            title={getEthernetString(lang, 'EthernetEyedropper')}
          >
            <Icon name="colorize" />
          </button>
        )}
        <div className="color-hex-field">
          <span className="color-hex-hash">#</span>
          <input
            type="text"
            value={hexInputText !== null ? hexInputText : hex.replace(/^#/, '')}
            placeholder="000000"
            maxLength={6}
            onFocus={() => setHexInputText(hex.replace(/^#/, ''))}
            onBlur={() => {
              if (hexInputText !== null && (hexInputText.length === 6 || hexInputText.length === 3)) {
                onChange(`#${hexInputText}`);
              }
              setHexInputText(null);
            }}
            onChange={(e) => {
              const val = e.currentTarget.value.replace(/[^0-9a-fA-F]/g, '').slice(0, 6);
              setHexInputText(val);
              if (val.length === 6 || val.length === 3) {
                onChange(`#${val}`);
              }
            }}
          />
        </div>
      </div>

      {/* Переключатель режимов слайдеров: RGB / HSV */}
      <div className="picker-mode-switch">
        <button
          type="button"
          className={buildClassName('picker-mode-tab', colorMode === 'rgb' && 'active')}
          onClick={() => setColorMode('rgb')}
        >
          RGB
        </button>
        <button
          type="button"
          className={buildClassName('picker-mode-tab', colorMode === 'hsv' && 'active')}
          onClick={() => setColorMode('hsv')}
        >
          HSV
        </button>
      </div>

      {/* Слайдеры в зависимости от выбранного режима */}
      {colorMode === 'rgb' ? (
        <div className="rgb-sliders">
          <div className="rgb-slider-row">
            <span className="rgb-label">R</span>
            <input
              type="range"
              min="0"
              max="255"
              value={r}
              className="rgb-range rgb-range-r"
              onChange={(e) => updateFromRgb(Number(e.currentTarget.value), g, b)}
            />
            <span className="rgb-value">{r}</span>
          </div>
          <div className="rgb-slider-row">
            <span className="rgb-label">G</span>
            <input
              type="range"
              min="0"
              max="255"
              value={g}
              className="rgb-range rgb-range-g"
              onChange={(e) => updateFromRgb(r, Number(e.currentTarget.value), b)}
            />
            <span className="rgb-value">{g}</span>
          </div>
          <div className="rgb-slider-row">
            <span className="rgb-label">B</span>
            <input
              type="range"
              min="0"
              max="255"
              value={b}
              className="rgb-range rgb-range-b"
              onChange={(e) => updateFromRgb(r, g, Number(e.currentTarget.value))}
            />
            <span className="rgb-value">{b}</span>
          </div>
        </div>
      ) : (
        <div className="rgb-sliders">
          <div className="rgb-slider-row">
            <span className="rgb-label">H</span>
            <input
              type="range"
              min="0"
              max="360"
              value={Math.round(h)}
              className="rgb-range rgb-range-hue"
              onChange={(e) => updateFromHsv(Number(e.currentTarget.value), s, v)}
            />
            <span className="rgb-value">{Math.round(h)}°</span>
          </div>
          <div className="rgb-slider-row">
            <span className="rgb-label">S</span>
            <input
              type="range"
              min="0"
              max="100"
              value={sPercent}
              className="rgb-range rgb-range-s"
              style={`--hsv-slider-track: linear-gradient(to right, ${rgbToHex(...hsvToRgb(h, 0, v))}, ${rgbToHex(...hsvToRgb(h, 1, v))})`}
              onChange={(e) => updateFromHsv(h, Number(e.currentTarget.value) / 100, v)}
            />
            <span className="rgb-value">{sPercent}%</span>
          </div>
          <div className="rgb-slider-row">
            <span className="rgb-label">V</span>
            <input
              type="range"
              min="0"
              max="100"
              value={vPercent}
              className="rgb-range rgb-range-v"
              style={`--hsv-slider-track: linear-gradient(to right, #000000, ${rgbToHex(...hsvToRgb(h, s, 1))})`}
              onChange={(e) => updateFromHsv(h, s, Number(e.currentTarget.value) / 100)}
            />
            <span className="rgb-value">{vPercent}%</span>
          </div>
        </div>
      )}
    </div>
  );
};

function createSolidColorPngBase64(hex: string): string {
  if (typeof document === 'undefined') return '';
  const canvas = document.createElement('canvas');
  canvas.width = 16;
  canvas.height = 16;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    ctx.fillStyle = hex;
    ctx.fillRect(0, 0, 16, 16);
    return canvas.toDataURL('image/png');
  }
  return '';
}

// Редактор всех 12 цветов (не гармошка) с выпадающим списком и вечнооткрытым RGB-пикером
const ThemeColorsEditor: FC<{
  colors?: Record<string, string>;
  onChange: (patch: Record<string, string>) => void;
}> = ({ colors, onChange }) => {
  const lang = useLang();
  const [selectedKey, setSelectedKey] = useState<string>('--color-primary');
  const [isDropdownOpen, setIsDropdownOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>();

  useEffect(() => {
    if (!isDropdownOpen) return undefined;
    const handleClickOutside = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setIsDropdownOpen(false);
      }
    };
    document.addEventListener('mousedown', handleClickOutside);
    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
    };
  }, [isDropdownOpen]);

  const currentColorHex = colors?.[selectedKey] || getComputedColorHex(selectedKey, ETH_DEFAULT_COLORS[selectedKey] || '#3b82f6');
  const selectedItem = COLOR_VARS.find((c) => c.key === selectedKey) || COLOR_VARS[6];

  const handleColorChange = (newHex: string) => {
    onChange({ [selectedKey]: newHex });
  };

  return (
    <div className="theme-editor-card">
      {/* Выпадающий список выбора цвета */}
      <div className="color-picker-select-wrapper" ref={dropdownRef}>
        <button
          type="button"
          className="color-picker-select-btn"
          onClick={() => setIsDropdownOpen(!isDropdownOpen)}
        >
          <span
            className="color-selected-swatch"
            style={`background-color: ${currentColorHex}`}
          />
          <span className="color-selected-title">{getEthernetString(lang, selectedItem.langKey)}</span>
          <span className={`color-select-chevron ${isDropdownOpen ? 'open' : ''}`}>▾</span>
        </button>

        {isDropdownOpen && (
          <div className="color-picker-dropdown-list custom-scroll">
            {COLOR_VARS.map((c) => {
              const hexVal = colors?.[c.key] || getComputedColorHex(c.key, ETH_DEFAULT_COLORS[c.key] || '#3b82f6');
              const isSelected = c.key === selectedKey;
              return (
                <button
                  type="button"
                  key={c.key}
                  className={buildClassName('color-picker-dropdown-item', isSelected && 'active')}
                  onClick={() => {
                    setSelectedKey(c.key);
                    setIsDropdownOpen(false);
                  }}
                >
                  <span
                    className="color-item-swatch"
                    style={`background-color: ${hexVal}`}
                  />
                  <span className="color-item-title">{getEthernetString(lang, c.langKey)}</span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Быстрые чипы всех 12 цветов для мгновенного переключения в 1 клик */}
      <div className="color-chips-grid">
        {COLOR_VARS.map((c) => {
          const hexVal = colors?.[c.key] || getComputedColorHex(c.key, ETH_DEFAULT_COLORS[c.key] || '#3b82f6');
          const isSelected = c.key === selectedKey;
          return (
            <button
              type="button"
              key={c.key}
              className={buildClassName('color-chip', isSelected && 'active')}
              style={`background-color: ${hexVal}`}
              onClick={() => setSelectedKey(c.key)}
              title={`${getEthernetString(lang, c.langKey)}: ${hexVal}`}
            />
          );
        })}
      </div>

      {/* Вечнооткрытый RGB / HSV пикер для выбранного цвета (с инлайн HEX полем) */}
      <CustomColorPicker
        key={selectedKey}
        hex={currentColorHex}
        liveKey={selectedKey}
        onChange={handleColorChange}
      />
    </div>
  );
};

function applyLiveRadii(radii: EthernetRadii) {
  const rUi = radii.ui ?? 16;
  const rIsland = rUi <= 12 ? rUi : (rUi + 8);
  const rTop = radii.topbar ?? (rUi + 8);
  const rFs = radii.foldersSidebar ?? (rUi + 8);
  const rMsg = radii.messages ?? 16;
  const rBtn = radii.buttons ?? 12;
  const rInp = radii.input ?? 24;
  const rAv = radii.avatars ?? 50;
  const s = document.documentElement.style;

  const vars: Record<string, string> = {
    '--border-radius-island': `${rIsland / 16}rem`,
    '--border-radius-modal': `${(rUi + 16) / 16}rem`,
    '--border-radius-default': `${rUi / 16}rem`,
    '--border-radius-pane': `${rIsland / 16}rem`,
    '--border-radius-ui': `${rUi}px`,
    '--border-radius-topbar': `${rTop}px`,
    '--border-radius-folders-sidebar': `${rFs / 16}rem`,
    '--border-radius-messages': `${rMsg / 16}rem`,
    '--border-radius-messages-small': `${Math.max(2, rMsg - 8) / 16}rem`,
    '--border-radius-button': `${rBtn / 16}rem`,
    '--border-radius-buttons': `${rBtn}px`,
    '--border-radius-default-small': `${Math.max(2, rBtn - 4) / 16}rem`,
    '--border-radius-default-tiny': `${Math.max(2, rBtn - 8) / 16}rem`,
    '--border-radius-input': `${rInp}px`,
    '--composer-pill-radius': `${rInp}px`,
    '--composer-control-radius': `${rInp}px`,
    '--avatar-radius': `${rAv}%`,
    '--border-radius-avatars': `${rAv}%`,
  };

  let rules = '';
  for (const [k, v] of Object.entries(vars)) {
    s.setProperty(k, v, 'important');
    rules += `${k}: ${v} !important;\n`;
  }

  let liveStyle = document.getElementById('ethernet-live-radii-override') as HTMLStyleElement | null;
  if (!liveStyle) {
    liveStyle = document.createElement('style');
    liveStyle.id = 'ethernet-live-radii-override';
    document.head.appendChild(liveStyle);
  } else if (document.head.lastElementChild !== liveStyle) {
    document.head.appendChild(liveStyle);
  }
  // Keep in sync on container layers too, because active theme CSS expands :root variables onto #MiddleColumn/#LeftColumn/etc.
  liveStyle.textContent = `
    :root, html, body, #root, #Main, .theme-dark, .theme-light, .component-theme-dark, .component-theme-light, [class*="component-theme-"], #LeftColumn, #MiddleColumn, #RightColumn, #FoldersSidebar, #Settings, .settings-content {
      ${rules}
    }
  `;
}

function applyDerivedPrimaryToRoot(root: HTMLElement, v: string): string {
  if (!/^#[0-9a-fA-F]{6}$/.test(v)) return '';
  const r = parseInt(v.slice(1, 3), 16);
  const g = parseInt(v.slice(3, 5), 16);
  const b = parseInt(v.slice(5, 7), 16);
  const derived: Record<string, string> = {
    '--color-primary-rgb': `${r}, ${g}, ${b}`,
    '--color-primary-shade': `color-mix(in srgb, ${v} 88%, black)`,
    '--color-primary-shade-darker': `color-mix(in srgb, ${v} 80%, black)`,
    '--color-primary-shade-rgb': `${Math.round(r * 0.88)}, ${Math.round(g * 0.88)}, ${Math.round(b * 0.88)}`,
    '--color-primary-tint': `color-mix(in srgb, ${v} 12%, transparent)`,
    '--color-primary-opacity': `color-mix(in srgb, ${v} 15%, transparent)`,
    '--color-primary-opacity-hover': `color-mix(in srgb, ${v} 25%, transparent)`,
    '--color-active': v,
    '--color-active-darker': `color-mix(in srgb, ${v} 80%, black)`,
    '--accent-color': v,
    '--accent-background-color': `color-mix(in srgb, ${v} 15%, transparent)`,
    '--accent-background-active-color': `color-mix(in srgb, ${v} 25%, transparent)`,
    '--color-interactive-active': v,
    '--color-telegram-blue': v,
    '--color-accent-own': v,
    '--color-reply-active': v,
    '--color-reply-own-active': v,
    '--color-borders-input': v,
  };
  let decls = '';
  for (const [dk, dv] of Object.entries(derived)) {
    root.style.setProperty(dk, dv, 'important');
    decls += `${dk}: ${dv} !important;\n`;
  }
  return decls;
}

function applyLiveColors(colors: Record<string, string>) {
  const root = document.documentElement;
  let rules = '';
  for (const [k, v] of Object.entries(colors)) {
    if (v) {
      root.style.setProperty(k, v, 'important');
      rules += `${k}: ${v} !important;\n`;
      if (k === '--color-background') {
        root.style.setProperty('--theme-background-color', v, 'important');
        root.style.setProperty('--color-background-sidebar', v, 'important');
        if (document.body) document.body.style.setProperty('--theme-background-color', v, 'important');
        rules += `--theme-background-color: ${v} !important;\n--color-background-sidebar: ${v} !important;\n`;
      }
      if (k === '--color-primary') {
        rules += applyDerivedPrimaryToRoot(root, v);
      }
    }
  }

  let liveStyle = document.getElementById('ethernet-live-color-override') as HTMLStyleElement | null;
  if (!liveStyle) {
    liveStyle = document.createElement('style');
    liveStyle.id = 'ethernet-live-color-override';
    document.head.appendChild(liveStyle);
  }

  liveStyle.textContent = `
    :root, html, body, #root, #Main, .theme-dark, .theme-light, .component-theme-dark, .component-theme-light, [class*="component-theme-"], #LeftColumn, #MiddleColumn, #RightColumn, #FoldersSidebar, #Settings, .settings-content {
      ${rules}
    }
  `;
}

// --- Главный компонент Редактора Темы ---
const SettingsEthernetThemeEditor: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();

  const [mod, setMod] = useState<EthernetMod>(() => {
    const initColors: Record<string, string> = {};
    for (const { key } of COLOR_VARS) {
      initColors[key] = getComputedColorHex(key, ETH_DEFAULT_COLORS[key] || '#3b82f6');
    }
    return {
      ...DEFAULT_MOD,
      colors: initColors,
    };
  });
  const [themeName, setThemeName] = useState<string | null>(null);
  const activeThemeNameRef = useRef<string | null>(null);
  activeThemeNameRef.current = themeName;
  const [wallpaperInfo, setWallpaperInfo] = useState<{ slug: string | null; file: string | null; originalPath?: string }>({ slug: null, file: null });
  const [isCssEditorOpen, setIsCssEditorOpen] = useState(false);

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  // Загружаем настройки, считываем активную тему и реальные цвета
  const loadThemeData = useLastCallback(async () => {
    let currentActiveName: string | null = null;
    let themeParsedMod: EthernetMod = {};

    const api = window.ethernetDesktop || window.hermesDesktop;
    const list = api ? await api.themesList() : [];
    const active = list?.find((t) => t.active);
    if (active) {
      currentActiveName = active.name.replace(/\.css$/, '');
      activeThemeNameRef.current = currentActiveName;
      setThemeName(currentActiveName);
      try {
        const raw = api ? await api.themeRead(active.name) : '';
        if (raw) {
          if (raw.trim().startsWith('{')) {
            try {
              const parsed = JSON.parse(raw);
              themeParsedMod = parsed.mod || (parsed.css ? cssToMod(parsed.css) : {});
            } catch {
              themeParsedMod = cssToMod(raw);
            }
          } else {
            themeParsedMod = cssToMod(raw);
          }
        }
      } catch { }
    } else {
      activeThemeNameRef.current = null;
      setThemeName(null);
    }

    const saved = (api ? await api.modGet() : null) || {};
    const hasActiveTheme = Boolean(active);

    // Считываем реальные цвета: приоритет у активной темы и live computed styles из DOM!
    // Stale saved.colors от предыдущих тем не должны перетирать цвета активной темы!
    const isLeakedLightGreen = (v?: string) => Boolean(v && /^(#4fae4e|rgb\(\s*79\s*,\s*174\s*,\s*78\s*\))$/i.test(v.trim()));
    const mergedColors: Record<string, string> = {};
    for (const key of Object.keys(ETH_DEFAULT_COLORS)) {
      const rawThemeColor = themeParsedMod.colors?.[key];
      const themeColor = (key === '--color-message-meta-own' && isLeakedLightGreen(rawThemeColor)) ? undefined : rawThemeColor;
      const rawSavedColor = hasActiveTheme ? undefined : saved.colors?.[key];
      const savedColor = (key === '--color-message-meta-own' && isLeakedLightGreen(rawSavedColor)) ? undefined : rawSavedColor;
      const rawLiveDomColor = key === '--color-message-meta-own' ? '' : getComputedColorHex(key, '');
      const fallbackMeta = key === '--color-message-meta-own'
        ? (themeParsedMod.colors?.['--color-text-meta-colored'] || saved.colors?.['--color-text-meta-colored'] || ETH_DEFAULT_COLORS[key])
        : ETH_DEFAULT_COLORS[key];
      mergedColors[key] = themeColor || savedColor || rawLiveDomColor || fallbackMeta || '#3b82f6';
    }
    for (const [k, v] of Object.entries(themeParsedMod.colors || {})) {
      if (v && !(k === '--color-message-meta-own' && isLeakedLightGreen(v))) {
        mergedColors[k] = v;
      }
    }

    const mergedRadii: EthernetRadii = {
      ...DEFAULT_MOD.radii,
      ...(hasActiveTheme ? {} : (saved.radii || {})),
      ...(themeParsedMod.radii || {}),
    };

    const nextMod: EthernetMod = {
      ...DEFAULT_MOD,
      ...(hasActiveTheme ? {} : saved),
      ...themeParsedMod,
      colors: mergedColors,
      radii: mergedRadii,
      chatWidth: themeParsedMod.chatWidth || saved.chatWidth || 'wide',
      profileOpenMode: themeParsedMod.profileOpenMode || saved.profileOpenMode || 'shift',
      mediaMessageWidth: themeParsedMod.mediaMessageWidth || saved.mediaMessageWidth || 'full',
      hideTitlebar: themeParsedMod.hideTitlebar !== undefined ? themeParsedMod.hideTitlebar : Boolean(saved.hideTitlebar),
      uiScale: themeParsedMod.uiScale ?? saved.uiScale ?? 100,
      emojiSidebar: themeParsedMod.emojiSidebar !== undefined ? themeParsedMod.emojiSidebar : Boolean(saved.emojiSidebar),
    };

    document.documentElement.setAttribute('data-chat-width', nextMod.chatWidth || 'wide');
    document.documentElement.setAttribute('data-profile-mode', nextMod.profileOpenMode || 'shift');
    document.documentElement.setAttribute('data-media-width', nextMod.mediaMessageWidth || 'full');
    document.documentElement.setAttribute('data-hide-titlebar', String(Boolean(nextMod.hideTitlebar)));
    document.documentElement.setAttribute('data-emoji-sidebar', String(Boolean(nextMod.emojiSidebar)));
    applyLiveRadii(mergedRadii);
    applyLiveColors(mergedColors);
    setMod(nextMod);
    if (nextMod.wallpaperFile && (nextMod.wallpaperFile.startsWith('#') || nextMod.wallpaperFile.startsWith('rgb'))) {
      setWallpaperSolidColor(nextMod.wallpaperFile);
      setIsWallpaperColorOpen(true);
    }

    fetch(`/ethernet/wallpaper.json?theme=${encodeURIComponent(currentActiveName || '')}`)
      .then((r) => r.json())
      .then((info) => {
        if (info && (info.file || info.slug)) {
          setWallpaperInfo(info);
          if (info.file && !nextMod.wallpaperFile) {
            setMod((prev) => ({
              ...prev,
              wallpaperFile: info.file,
              wallpaperKind: info.kind || (/\.(mp4|webm)$/i.test(info.file) ? 'video' : 'image'),
            }));
          }
          if (info.file && (info.file.startsWith('#') || info.file.startsWith('rgb'))) {
            setWallpaperSolidColor(info.file);
            setIsWallpaperColorOpen(true);
          }
        } else {
          setWallpaperInfo({ slug: null, file: null });
          setIsWallpaperColorOpen(false);
        }
      })
      .catch(() => { });
  });

  const latestSaveRef = useRef<(() => Promise<void>) | null>(null);
  const latestModRef = useRef<EthernetMod | null>(null);

  useEffect(() => {
    if (!isActive) return undefined;
    loadThemeData();
    return () => {
      if ((window as any).__ethSaveTimer) {
        clearTimeout((window as any).__ethSaveTimer);
        (window as any).__ethSaveTimer = null;
      }
      const savePromise = latestSaveRef.current ? latestSaveRef.current() : Promise.resolve();
      Promise.resolve(savePromise).finally(() => {
        const currentName = activeThemeNameRef.current || (window as any).__ethernetActiveTheme;
        const loader = (window as any).ethernet || (window as any).hermes;
        if (currentName && currentName !== 'default' && loader?.applyTheme) {
          loader.applyTheme(currentName);
        } else {
          const liveStyle = document.getElementById('ethernet-live-color-override');
          if (liveStyle) {
            liveStyle.remove();
          }
          const liveRadiiStyle = document.getElementById('ethernet-live-radii-override');
          if (liveRadiiStyle) {
            liveRadiiStyle.remove();
          }
          if (latestModRef.current && loader?.applyMod) {
            loader.applyMod(latestModRef.current);
          }
        }
      });
    };
  }, [isActive, loadThemeData]);

  // Живое сохранение и применение мода в моменте
  const update = useLastCallback(async (patch: Partial<EthernetMod>, replaceColors = false) => {
    setMod((prev) => {
      const next: EthernetMod = {
        ...prev,
        ...patch,
      };
      if (patch.colors) {
        next.colors = replaceColors ? { ...patch.colors } : { ...(prev.colors || {}), ...patch.colors };
      }
      if (patch.radii) {
        next.radii = { ...(prev.radii || {}), ...patch.radii };
      }
      if (patch.blurTargets) {
        next.blurTargets = { ...(prev.blurTargets || {}), ...patch.blurTargets };
      }
      if ('wallpaperFile' in patch) {
        if (!patch.wallpaperFile) {
          delete next.wallpaperFile;
          delete next.wallpaperKind;
          delete next.wallpaperOriginalPath;
        } else {
          next.wallpaperFile = patch.wallpaperFile;
          next.wallpaperKind = patch.wallpaperKind;
          next.wallpaperOriginalPath = patch.wallpaperOriginalPath;
        }
      }
      latestModRef.current = next;

      if (patch.chatWidth) {
        document.documentElement.setAttribute('data-chat-width', patch.chatWidth);
      }
      if (patch.profileOpenMode) {
        document.documentElement.setAttribute('data-profile-mode', patch.profileOpenMode);
      }
      if (patch.mediaMessageWidth) {
        document.documentElement.setAttribute('data-media-width', patch.mediaMessageWidth);
      }
      if (patch.hideTitlebar !== undefined) {
        document.documentElement.setAttribute('data-hide-titlebar', String(patch.hideTitlebar));
      }
      if (patch.emojiSidebar !== undefined) {
        document.documentElement.setAttribute('data-emoji-sidebar', String(Boolean(patch.emojiSidebar)));
      }
      window.dispatchEvent(new CustomEvent('ethernet:mod-changed', { detail: next }));
      if (patch.uiScale !== undefined) {
        const zoomDesktop = window.ethernetDesktop || window.hermesDesktop;
        zoomDesktop?.windowSetZoom?.(Math.max(75, Math.min(150, patch.uiScale)) / 100).catch(() => { });
      }

      if (next.radii) {
        applyLiveRadii(next.radii);
      }

      if (patch.colors) {
        for (const [k, v] of Object.entries(patch.colors)) {
          if (!v) {
            document.documentElement.style.removeProperty(k);
          }
        }
        applyLiveColors(next.colors || {});
      }

      const desktopApi = window.ethernetDesktop || window.hermesDesktop;
      const loaderApi = window.ethernet || window.hermes;

      const performSave = async () => {
        if (loaderApi?.applyMod) loaderApi.applyMod(next);
        if (desktopApi) {
          await desktopApi.modSet(next);
        }

        // Если активна именованная сохраненная тема — сохраняем на диск (не сбрасывая live-override во время редактирования)
        const currentThemeName = activeThemeNameRef.current || themeName;
        if (currentThemeName && currentThemeName !== 'default' && desktopApi) {
          const css = modToCss(next, currentThemeName, next.customCss);
          const wpFile = 'wallpaperFile' in patch ? patch.wallpaperFile : next.wallpaperFile;
          const isColor = typeof wpFile === 'string' && (wpFile.startsWith('#') || wpFile.startsWith('rgb'));
          const wpInfo = (wpFile) ? {
            file: wpFile,
            kind: isColor ? 'color' : (next.wallpaperKind || (wpFile && /\.(mp4|webm)$/i.test(wpFile) ? 'video' : 'image')),
            slug: isColor ? 'color' : (wallpaperInfo?.slug || wpFile.replace(/\.[^.]+$/, '')),
            originalPath: wallpaperInfo?.originalPath || (isColor ? wpFile : undefined),
          } : undefined;
          await desktopApi.themeSave(currentThemeName, css, wpInfo);
          await desktopApi.themeActivate(currentThemeName);
        }
        if (desktopApi?.trimMemory) {
          desktopApi.trimMemory().catch(() => { });
        }
      };

      latestSaveRef.current = performSave;

      // Дебаунс сохранения на диск и синхронизации файлов темы для плавности и защиты от всплесков памяти
      if ((window as any).__ethSaveTimer) clearTimeout((window as any).__ethSaveTimer);
      (window as any).__ethSaveTimer = setTimeout(() => {
        (window as any).__ethSaveTimer = null;
        performSave();
      }, 300);
      return next;
    });
  });

  const [isWallpaperColorOpen, setIsWallpaperColorOpen] = useState(false);
  const [wallpaperSolidColor, setWallpaperSolidColor] = useState<string>('#16171a');

  const updateRadius = useLastCallback((key: keyof EthernetRadii, val: number) => {
    const currentRadii = mod.radii || {
      ui: 16,
      topbar: 24,
      foldersSidebar: 24,
      messages: 16,
      buttons: 12,
      input: 24,
      avatars: 50,
    };
    const nextRadii = {
      ...currentRadii,
      [key]: val,
    };
    applyLiveRadii(nextRadii);
    update({
      radii: nextRadii,
    });
  });

  // Обои
  const handleWallpaperPick = useLastCallback(async () => {
    const desktopApi = window.ethernetDesktop || window.hermesDesktop;
    if (!desktopApi) return;
    try {
      const picked = await desktopApi.pickFile('wallpaper');
      if (!picked) return;
      const activeName = themeName || 'default';
      const res = await desktopApi.wallpaperSetFile({
        name: picked.name,
        path: picked.path,
        originalPath: picked.path || picked.name,
        base64: picked.content,
        themeName: activeName,
      });
      const filename = res?.file || (typeof res === 'string' ? `${res}.png` : res?.slug ? `${res.slug}.png` : '');
      const isVideo = filename.endsWith('.mp4') || filename.endsWith('.webm');
      setWallpaperInfo({
        slug: res?.slug || (typeof res === 'string' ? res : 'custom'),
        file: filename,
        originalPath: res?.originalPath || picked.path || picked.name,
      });
      setIsWallpaperColorOpen(false);
      update({ wallpaperFile: filename, wallpaperKind: isVideo ? 'video' : 'image' });
      const loaderApi = window.ethernet || window.hermes;
      if (loaderApi?.wallpaperSet) {
        loaderApi.wallpaperSet(filename, isVideo ? 'video' : 'image');
      }
    } catch (err) {
      console.error('[SettingsEthernetThemeEditor] Wallpaper set error:', err);
    }
  });

  const handleWallpaperColorChange = useLastCallback(async (hex: string) => {
    setWallpaperSolidColor(hex);
    setWallpaperInfo({ slug: 'color', file: hex, originalPath: hex });
    update({ wallpaperFile: hex, wallpaperKind: 'color' });
    const loaderApi = window.ethernet || window.hermes;
    if (loaderApi?.wallpaperSet) {
      loaderApi.wallpaperSet(hex, 'color');
    }
    const desktopApi = window.ethernetDesktop || window.hermesDesktop;
    if (desktopApi) {
      try {
        const activeName = themeName || 'default';
        desktopApi.wallpaperSetFile({
          file: hex,
          kind: 'color',
          originalPath: hex,
          themeName: activeName,
        });
      } catch (err) {
        console.error('[SettingsEthernetThemeEditor] Wallpaper color set error:', err);
      }
    }
  });

  const handleWallpaperClear = useLastCallback(async () => {
    const desktopApi = window.ethernetDesktop || window.hermesDesktop;
    const activeName = themeName || 'default';
    if (desktopApi) {
      await desktopApi.wallpaperClear(activeName);
    }
    setWallpaperInfo({ slug: null, file: null, originalPath: undefined });
    setIsWallpaperColorOpen(false);
    update({ wallpaperFile: null as any, wallpaperKind: null as any, wallpaperOriginalPath: undefined });
    const loaderApi = window.ethernet || window.hermes;
    if (loaderApi?.wallpaperClear) {
      loaderApi.wallpaperClear();
    }
  });

  const handleOpenTelegramWallpapers = useLastCallback(() => {
    (window as any).__ethernetWallpapersReturnToThemeEditor = true;
    getActions().openSettingsScreen({ screen: SettingsScreens.GeneralChatBackground });
  });

  const handleOpenCssEditor = useLastCallback(() => {
    setIsCssEditorOpen(true);
  });

  const handleSaveCssFromEditor = useLastCallback(async (name: string, newCss: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    const activeName = (name || themeName || getEthernetString(lang, 'EthernetCustomThemeName')).trim();
    if (api) {
      await api.themeSave(activeName, newCss);
      await api.themeActivate(activeName);
    }
    const parsedMod = cssToMod(newCss);
    update(parsedMod);
    if (loader?.applyTheme) {
      await loader.applyTheme(activeName);
    }
    setThemeName(activeName);
    setIsCssEditorOpen(false);
  });

  const radii = mod.radii || {
    ui: mod.borderRadius ?? 16,
    topbar: (mod.borderRadius ?? 16) + 8,
    foldersSidebar: (mod.borderRadius ?? 16) + 8,
    messages: mod.borderRadius ?? 16,
    buttons: mod.borderRadius ? Math.max(2, mod.borderRadius - 4) : 12,
    input: 24,
    avatars: 50,
  };

  return (
    <div className="settings-content custom-scroll theme-editor">
      {/* 1. Кнопка "Редактировать CSS-код" в обычном стиле острова */}
      <Island className="theme-editor-island-btn">
        <ListItem
          icon="edit"
          ripple
          narrow
          onClick={handleOpenCssEditor}
        >
          <span className="title">{getEthernetString(lang, 'EthernetEditCssCode')}</span>
        </ListItem>
      </Island>

      {/* 2. Цвета [Не гармошка, заголовок над контейнером] */}
      <IslandTitle>{getEthernetString(lang, 'EthernetSectionColors')}</IslandTitle>
      <ThemeColorsEditor
        colors={mod.colors}
        onChange={(newColors) => update({ colors: newColors })}
      />

      {/* 3. Анимации [Не гармошка, заголовок над контейнером] */}
      <IslandTitle>{getEthernetString(lang, 'EthernetSectionAnimations')}</IslandTitle>
      <Island className="theme-editor-card">
        <Checkbox
          label={getEthernetString(lang, 'EthernetAnimationsOff')}
          checked={Boolean(mod.animationsDisabled)}
          onChange={(e) => update({ animationsDisabled: e.currentTarget.checked })}
        />
        {!mod.animationsDisabled && (
          <>
            <RangeSlider
              label={getEthernetString(lang, 'EthernetAnimationSpeed')}
              min={50}
              max={1000}
              step={10}
              value={mod.animationDuration || 300}
              onChange={(d) => update({ animationDuration: d })}
            />
            <BezierEditor
              curve={mod.animationCurve || '0.33, 1, 0.68, 1'}
              duration={mod.animationDuration || 300}
              onChange={(curve) => update({ animationCurve: curve })}
            />
          </>
        )}
      </Island>

      {/* 4. Обои [Не гармошка, заголовок над контейнером] */}
      <IslandTitle>{getEthernetString(lang, 'EthernetSectionWallpaper')}</IslandTitle>
      <Island className="theme-editor-card">
        <div className="theme-editor-buttons-row">
          <Button onClick={handleWallpaperPick} className="block">
            {getEthernetString(lang, 'EthernetWallpaperPick')}
          </Button>
          <Button
            onClick={() => {
              const nextOpen = !isWallpaperColorOpen;
              setIsWallpaperColorOpen(nextOpen);
              if (nextOpen) {
                handleWallpaperColorChange(wallpaperSolidColor || '#ff65a9');
              }
            }}
            color={isWallpaperColorOpen ? 'primary' : 'translucent'}
            className="block"
          >
            {getEthernetString(lang, 'EthernetWallpaperColor')}
          </Button>
          {(wallpaperInfo.slug || wallpaperInfo.file) && (
            <Button onClick={handleWallpaperClear} color="translucent" className="block">
              {getEthernetString(lang, 'EthernetWallpaperClear')}
            </Button>
          )}
        </div>
        <div className="theme-editor-buttons-row" style="margin-top: 0.5rem;">
          <Button onClick={handleOpenTelegramWallpapers} color="translucent" className="block">
            {getEthernetString(lang, 'EthernetWallpaperTelegram')}
          </Button>
        </div>
        {wallpaperInfo.file && (
          <div className="wallpaper-preview-box">
            {typeof wallpaperInfo.file === 'string' && (wallpaperInfo.file.startsWith('#') || wallpaperInfo.file.startsWith('rgb')) ? (
              <div
                className="wallpaper-thumb"
                style={`background-color: ${wallpaperInfo.file}; width: 100%; height: 6rem; border-radius: var(--border-radius-default-small);`}
              />
            ) : wallpaperInfo.file.endsWith('.mp4') || wallpaperInfo.file.endsWith('.webm') ? (
              <video src={`/ethernet/wallpapers/${wallpaperInfo.file}`} autoPlay loop muted playsInline className="wallpaper-thumb" />
            ) : (
              <img src={`/ethernet/wallpapers/${wallpaperInfo.file}`} alt="" className="wallpaper-thumb" />
            )}
          </div>
        )}
        {isWallpaperColorOpen && (
          <div className="wallpaper-color-picker-box">
            <CustomColorPicker
              hex={wallpaperSolidColor}
              onChange={handleWallpaperColorChange}
            />
          </div>
        )}
      </Island>

      {/* 5. Гармошка "Скругления" с отдельным параметром топбара и калиброванными диапазонами */}
      <Section title={getEthernetString(lang, 'EthernetSectionRounding')}>
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusUi')}
          min={0}
          max={24}
          value={radii.ui ?? 16}
          onChange={(v) => updateRadius('ui', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusTopbar')}
          min={0}
          max={28}
          value={radii.topbar ?? ((radii.ui ?? 16) + 8)}
          onChange={(v) => updateRadius('topbar', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusFoldersSidebar')}
          min={0}
          max={28}
          value={radii.foldersSidebar ?? ((radii.ui ?? 16) + 8)}
          onChange={(v) => updateRadius('foldersSidebar', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusMessages')}
          min={0}
          max={24}
          value={radii.messages ?? 16}
          onChange={(v) => updateRadius('messages', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusInput')}
          min={0}
          max={26}
          value={radii.input ?? 24}
          onChange={(v) => updateRadius('input', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusButtons')}
          min={0}
          max={20}
          value={radii.buttons ?? 12}
          onChange={(v) => updateRadius('buttons', v)}
        />
        <RangeSlider
          label={getEthernetString(lang, 'EthernetRadiusAvatars')}
          min={0}
          max={50}
          value={radii.avatars ?? 50}
          onChange={(v) => updateRadius('avatars', v)}
        />
      </Section>

      {/* 6. Гармошка "Чат" */}
      <Section title={getEthernetString(lang, 'EthernetSectionChat')}>
        {/* Ширина чата */}
        <div className="theme-editor-inline-group">
          <h4 className="theme-editor-group-title">{getEthernetString(lang, 'EthernetChatWidth')}</h4>
          <div className="anim-presets chat-width-presets">
            {[
              { key: 'default', label: getEthernetString(lang, 'EthernetWidthDefault') },
              { key: 'wide', label: getEthernetString(lang, 'EthernetWidthWide') },
              { key: 'full', label: getEthernetString(lang, 'EthernetWidthFull') },
            ].map(({ key, label }) => (
              <button
                type="button"
                key={key}
                className={buildClassName('anim-preset', (mod.chatWidth || 'default') === key && 'active')}
                onClick={() => update({ chatWidth: key })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Выравнивание своих сообщений */}
        <div className="theme-editor-inline-group" style="margin-top: 0.75rem;">
          <h4 className="theme-editor-group-title">{getEthernetString(lang, 'EthernetMessageAlignOwn')}</h4>
          <div className="anim-presets chat-width-presets">
            {[
              { key: 'left', label: getEthernetString(lang, 'EthernetAlignLeft') },
              { key: 'center', label: getEthernetString(lang, 'EthernetAlignCenter') },
              { key: 'right', label: getEthernetString(lang, 'EthernetAlignRight') },
            ].map(({ key, label }) => (
              <button
                type="button"
                key={key}
                className={buildClassName('anim-preset', (mod.messageAlignOwn || 'right') === key && 'active')}
                onClick={() => update({ messageAlignOwn: key as any })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Выравнивание чужих сообщений */}
        <div className="theme-editor-inline-group" style="margin-top: 0.75rem;">
          <h4 className="theme-editor-group-title">{getEthernetString(lang, 'EthernetMessageAlignOther')}</h4>
          <div className="anim-presets chat-width-presets">
            {[
              { key: 'left', label: getEthernetString(lang, 'EthernetAlignLeft') },
              { key: 'center', label: getEthernetString(lang, 'EthernetAlignCenter') },
              { key: 'right', label: getEthernetString(lang, 'EthernetAlignRight') },
            ].map(({ key, label }) => (
              <button
                type="button"
                key={key}
                className={buildClassName('anim-preset', (mod.messageAlignOther || 'left') === key && 'active')}
                onClick={() => update({ messageAlignOther: key as any })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Ширина сообщений с медиа */}
        <div className="theme-editor-inline-group" style="margin-top: 0.75rem;">
          <h4 className="theme-editor-group-title">{getEthernetString(lang, 'EthernetMediaMessageWidth')}</h4>
          <div className="anim-presets chat-width-presets">
            {[
              { key: 'standard', label: getEthernetString(lang, 'EthernetMediaWidthStandard') },
              { key: 'wide', label: getEthernetString(lang, 'EthernetMediaWidthWide') },
              { key: 'full', label: getEthernetString(lang, 'EthernetMediaWidthFull') },
            ].map(({ key, label }) => (
              <button
                type="button"
                key={key}
                className={buildClassName('anim-preset', (mod.mediaMessageWidth || 'full') === key && 'active')}
                onClick={() => update({ mediaMessageWidth: key as any })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Режим открытия профиля */}
        <div className="theme-editor-inline-group" style="margin-top: 0.75rem;">
          <h4 className="theme-editor-group-title">{getEthernetString(lang, 'EthernetProfileOpenMode')}</h4>
          <div className="anim-presets chat-width-presets">
            {[
              { key: 'shift', label: getEthernetString(lang, 'EthernetProfileOpenModeShift') },
              { key: 'overlay', label: getEthernetString(lang, 'EthernetProfileOpenModeOverlay') },
            ].map(({ key, label }) => (
              <button
                type="button"
                key={key}
                className={buildClassName('anim-preset', (mod.profileOpenMode || 'shift') === key && 'active')}
                onClick={() => update({ profileOpenMode: key as any })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </Section>

      {/* 7. Другие настройки [Не гармошка, заголовок над контейнером] */}
      <IslandTitle>
        {getEthernetString(lang, 'EthernetSectionOther')}
      </IslandTitle>
      <Island className="theme-editor-card">
        <Checkbox
          label={getEthernetString(lang, 'EthernetHideTitlebar')}
          checked={Boolean(mod.hideTitlebar)}
          onChange={(e) => update({ hideTitlebar: e.currentTarget.checked })}
        />
        <Checkbox
          label={getEthernetString(lang, 'EthernetEmojiSidebar')}
          checked={Boolean(mod.emojiSidebar)}
          onChange={(e) => update({ emojiSidebar: e.currentTarget.checked })}
        />
        <div className="theme-editor-inline-group" style="margin-top: 0.75rem;">
          <RangeSlider
            label={getEthernetString(lang, 'EthernetUiScale')}
            min={75}
            max={125}
            step={5}
            value={mod.uiScale ?? 100}
            renderValue={(v) => `${v}%`}
            onChange={(val) => update({ uiScale: val })}
          />
          <div className="anim-presets chat-width-presets" style="margin-top: 0.5rem;">
            {[85, 100, 115].map((pct) => (
              <button
                type="button"
                key={pct}
                className={buildClassName('anim-preset', (mod.uiScale ?? 100) === pct && 'active')}
                onClick={() => update({ uiScale: pct })}
              >
                {pct}%
              </button>
            ))}
          </div>
        </div>
      </Island>

      <ThemeCssEditorModal
        isOpen={isCssEditorOpen}
        themeName={themeName || getEthernetString(lang, 'EthernetCustomThemeName')}
        initialCss={modToCss(mod, themeName || getEthernetString(lang, 'EthernetCustomThemeName'), mod.customCss)}
        onClose={() => setIsCssEditorOpen(false)}
        onSave={handleSaveCssFromEditor}
      />
    </div>
  );
};

// --- Интерактивный график cubic-bezier ---
const BezierEditor: FC<{
  curve: string;
  duration?: number;
  onChange: (curve: string) => void;
}> = ({ curve, duration = 300, onChange }) => {
  const nums = curve.split(',').map((n) => parseFloat(n.trim()));
  const [x1, y1, x2, y2] = nums.length === 4 ? nums : [0.33, 1, 0.68, 1];

  const svgRef = useRef<SVGSVGElement>();
  const [isHovered, setIsHovered] = useState(false);

  const padX = 30;
  const width = 200;
  const baseY = 130;
  const unitH = 80;

  const toSvgX = (x: number) => padX + x * width;
  const toSvgY = (y: number) => baseY - y * unitH;

  const fromSvgX = (px: number) => (px - padX) / width;
  const fromSvgY = (py: number) => (baseY - py) / unitH;

  const numsRef = useRef([x1, y1, x2, y2]);
  numsRef.current = [x1, y1, x2, y2];

  const handlePointerDown = (point: 1 | 2) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();

    const updateCoord = (clientX: number, clientY: number) => {
      if (!svgRef.current) return;
      const rect = svgRef.current.getBoundingClientRect();
      const scaleX = 260 / rect.width;
      const scaleY = 180 / rect.height;
      const px = (clientX - rect.left) * scaleX;
      const py = (clientY - rect.top) * scaleY;

      const rawX = Math.round(Math.max(0, Math.min(1, fromSvgX(px))) * 100) / 100;
      const rawY = Math.round(Math.max(-0.5, Math.min(1.5, fromSvgY(py))) * 100) / 100;

      const [curX1, curY1, curX2, curY2] = numsRef.current;
      if (point === 1) {
        onChange(`${rawX}, ${rawY}, ${curX2}, ${curY2}`);
      } else {
        onChange(`${curX1}, ${curY1}, ${rawX}, ${rawY}`);
      }
    };

    updateCoord(e.clientX, e.clientY);

    const onPointerMove = (moveEvt: PointerEvent) => {
      updateCoord(moveEvt.clientX, moveEvt.clientY);
    };

    const onPointerUp = () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerUp);
    };

    window.addEventListener('pointermove', onPointerMove, { passive: true });
    window.addEventListener('pointerup', onPointerUp, { once: true });
    window.addEventListener('pointercancel', onPointerUp, { once: true });
  };

  const p0 = { x: toSvgX(0), y: toSvgY(0) };
  const p1 = { x: toSvgX(x1), y: toSvgY(y1) };
  const p2 = { x: toSvgX(x2), y: toSvgY(y2) };
  const p3 = { x: toSvgX(1), y: toSvgY(1) };
  const pathD = `M ${p0.x} ${p0.y} C ${p1.x} ${p1.y}, ${p2.x} ${p2.y}, ${p3.x} ${p3.y}`;

  return (
    <div
      className="bezier-editor"
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
    >
      <div className="bezier-visual-row">
        <svg
          ref={svgRef}
          className="bezier-svg"
          viewBox="0 0 260 180"
        >
          {/* Рамка единичной области (0,0) -> (1,1) */}
          <rect
            x={toSvgX(0)}
            y={toSvgY(1)}
            width={width}
            height={unitH}
            className="bezier-unit-box"
          />

          {/* Диагональная направляющая */}
          <line
            x1={toSvgX(0)}
            y1={toSvgY(0)}
            x2={toSvgX(1)}
            y2={toSvgY(1)}
            className="bezier-diagonal-line"
          />

          {/* Связующие линии (негативный контраст) */}
          <line
            x1={p0.x}
            y1={p0.y}
            x2={p1.x}
            y2={p1.y}
            className="bezier-handle-line"
          />
          <line
            x1={p3.x}
            y1={p3.y}
            x2={p2.x}
            y2={p2.y}
            className="bezier-handle-line"
          />

          {/* Кривая Безье */}
          <path d={pathD} className="bezier-curve" />

          {/* Концы (P0, P3) */}
          <circle cx={p0.x} cy={p0.y} r="3.5" className="bezier-endpoint" />
          <circle cx={p3.x} cy={p3.y} r="3.5" className="bezier-endpoint" />

          {/* Негативная ручка P1 */}
          <g
            className="bezier-handle-group"
            onPointerDown={handlePointerDown(1)}
            style="cursor: grab;"
          >
            <circle cx={p1.x} cy={p1.y} r="8" className="bezier-handle-outer" />
            <circle cx={p1.x} cy={p1.y} r="3" className="bezier-handle-inner" />
          </g>

          {/* Негативная ручка P2 */}
          <g
            className="bezier-handle-group"
            onPointerDown={handlePointerDown(2)}
            style="cursor: grab;"
          >
            <circle cx={p2.x} cy={p2.y} r="8" className="bezier-handle-outer" />
            <circle cx={p2.x} cy={p2.y} r="3" className="bezier-handle-inner" />
          </g>
        </svg>

        {/* Анимированный кубик Preview */}
        <div className="bezier-preview-column">
          <div className="bezier-preview-track">
            <div
              className={buildClassName('bezier-preview-cube', isHovered && 'hovered')}
              style={`animation-duration: ${duration}ms; animation-timing-function: cubic-bezier(${curve});`}
            />
          </div>
        </div>
      </div>

      {/* Координаты — сетка 2x2 в телеграмовском стиле */}
      <div className="bezier-coords-grid">
        <div className="bezier-coord">
          <span className="bezier-coord-label">X₁</span>
          <input
            type="number"
            min={0}
            max={1}
            step={0.01}
            value={x1}
            onChange={(e) => onChange(`${Number(e.currentTarget.value)}, ${y1}, ${x2}, ${y2}`)}
          />
        </div>
        <div className="bezier-coord">
          <span className="bezier-coord-label">Y₁</span>
          <input
            type="number"
            min={-0.5}
            max={1.5}
            step={0.01}
            value={y1}
            onChange={(e) => onChange(`${x1}, ${Number(e.currentTarget.value)}, ${x2}, ${y2}`)}
          />
        </div>
        <div className="bezier-coord">
          <span className="bezier-coord-label">X₂</span>
          <input
            type="number"
            min={0}
            max={1}
            step={0.01}
            value={x2}
            onChange={(e) => onChange(`${x1}, ${y1}, ${Number(e.currentTarget.value)}, ${y2}`)}
          />
        </div>
        <div className="bezier-coord">
          <span className="bezier-coord-label">Y₂</span>
          <input
            type="number"
            min={-0.5}
            max={1.5}
            step={0.01}
            value={y2}
            onChange={(e) => onChange(`${x1}, ${y1}, ${x2}, ${Number(e.currentTarget.value)}`)}
          />
        </div>
      </div>
    </div>
  );
};

export default memo(SettingsEthernetThemeEditor);
