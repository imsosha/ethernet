import type { FC } from '../../../lib/teact/teact';
import { memo, useEffect, useState } from '../../../lib/teact/teact';
import { getActions } from '../../../global';

import { SettingsScreens } from '../../../types';

import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';
import buildClassName from '../../../util/buildClassName';
import {
  buildUniversalThemeJson,
  cssToMod,
  modToCss,
  parseUniversalTheme,
  type UniversalThemePlugin,
} from '../../../util/ethernetThemeUtils';
import { formatVersion, isSvgIcon, sanitizeSvg } from '../../../util/svgIconUtils';
import { getEthernetString } from '../../../util/ethernetLang';

import asteriskIconSvg from '../../../assets/ethernet-icons/asterisk-icon-colored.svg?raw';
import Island from '../../gili/layout/Island';
import Button from '../../ui/Button';
import ConfirmDialog from '../../ui/ConfirmDialog';
import Icon from '../../common/icons/Icon';
import ListItem from '../../ui/ListItem';
import Loading from '../../ui/Loading';
import PromptDialog from '../../modals/prompt/PromptDialog';
import DocumentationModal from './DocumentationModal';
import EthernetColoredIcon from './EthernetColoredIcon';
import ThemeCssEditorModal from './ThemeCssEditorModal';
import { ETH_DEFAULT_COLORS } from './SettingsEthernetThemeEditor';

import styles from './SettingsEthernetThemes.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type ThemeInfo = {
  name: string;
  rawName?: string;
  displayName?: string;
  version?: string;
  author?: string;
  description?: string;
  icon?: string;
  pluginsCount?: number;
  hasPlugins?: boolean;
  active: boolean;
};

function normalizeThemeKey(value?: string): string {
  return String(value || '').trim().toLowerCase().replace(/[\s_-]+/g, '');
}

function matchesThemeDependency(dep: string | undefined, ...candidates: (string | undefined)[]): boolean {
  if (!dep) return false;
  const normalizedCandidates = candidates.map(normalizeThemeKey).filter(Boolean);
  if (normalizedCandidates.length === 0) return false;
  return dep
    .split(/[,;|]/)
    .map(normalizeThemeKey)
    .some((part) => Boolean(part) && normalizedCandidates.includes(part));
}

function normalizeThemeMod(extractedMod: any, prevMod: any = {}) {
  return {
    ...extractedMod,
    colors: extractedMod?.colors ? { ...extractedMod.colors } : {},
    radii: extractedMod?.radii ? { ...extractedMod.radii } : {},
    blurStrength: extractedMod?.blurStrength ?? 0,
    blurGlare: extractedMod?.blurGlare ?? 0,
    blurRefraction: extractedMod?.blurRefraction ?? 0,
    blurTargets: extractedMod?.blurTargets ? { ...extractedMod.blurTargets } : {},
    animationsDisabled: Boolean(extractedMod?.animationsDisabled),
    disableSnapEffect: Boolean(extractedMod?.disableSnapEffect),
    animationDuration: extractedMod?.animationDuration,
    animationCurve: extractedMod?.animationCurve,
    chatWidth: extractedMod?.chatWidth || 'wide',
    messageAlignOwn: extractedMod?.messageAlignOwn || 'right',
    messageAlignOther: extractedMod?.messageAlignOther || 'left',
    profileOpenMode: extractedMod?.profileOpenMode || 'shift',
    mediaMessageWidth: extractedMod?.mediaMessageWidth || 'full',
    hideTitlebar: extractedMod?.hideTitlebar !== undefined ? Boolean(extractedMod.hideTitlebar) : Boolean(prevMod?.hideTitlebar),
    uiScale: extractedMod?.uiScale ?? 100,
    emojiSidebar: Boolean(extractedMod?.emojiSidebar),
    customCss: extractedMod?.customCss || '',
  };
}

function buildDefaultThemeMod(prevMod: any = {}) {
  return {
    colors: { ...ETH_DEFAULT_COLORS },
    radii: {
      ui: 16,
      topbar: 24,
      foldersSidebar: 24,
      messages: 16,
      buttons: 12,
      input: 24,
      avatars: 50,
    },
    blurStrength: 20,
    blurGlare: 40,
    blurRefraction: 60,
    blurTargets: {
      bubbles: true,
      header: false,
      menus: false,
      sidebar: true,
    },
    animationsDisabled: false,
    disableSnapEffect: false,
    animationDuration: 90,
    animationCurve: '0.03, 0.97, 0.19, 0.99',
    chatWidth: 'wide',
    messageAlignOwn: 'left' as const,
    messageAlignOther: 'left' as const,
    profileOpenMode: 'shift' as const,
    mediaMessageWidth: 'standard' as const,
    hideTitlebar: Boolean(prevMod?.hideTitlebar),
    uiScale: 100,
    emojiSidebar: false,
    customCss: '',
    wallpaperFile: undefined,
    wallpaperKind: undefined,
  };
}

const SettingsEthernetThemes: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();
  const { openSettingsScreen, openChatByUsername } = getActions();

  const openThemeEditor = useLastCallback(() => {
    openSettingsScreen({ screen: SettingsScreens.EthernetThemeEditor });
  });

  const openThemeChannel = useLastCallback(() => {
    openChatByUsername({ username: 'ethTheme' });
  });

  const [themes, setThemes] = useState<ThemeInfo[] | undefined>();
  const [editingName, setEditingName] = useState<string | undefined>();
  const [editingCss, setEditingCss] = useState('');
  const [deletingName, setDeletingName] = useState<string | undefined>();
  const [isSaveModalOpen, setIsSaveModalOpen] = useState(false);
  const [isDocsModalOpen, setIsDocsModalOpen] = useState(false);
  const [newThemeName, setNewThemeName] = useState('');
  const [pendingImport, setPendingImport] = useState<{
    themeName: string;
    parsed: ReturnType<typeof parseUniversalTheme>;
    dangerousSummary: string;
    safePlugins: UniversalThemePlugin[];
    allValidPlugins: UniversalThemePlugin[];
  } | undefined>();

  const loadThemes = useLastCallback(async () => {
    try {
      const api = window.ethernetDesktop || window.hermesDesktop;
      const list = api ? await api.themesList() : [];
      setThemes(list || []);
    } catch (err) {
      // eslint-disable-next-line no-console
      console.error('[ethernet] themesList failed:', err);
      setThemes([]);
    }
  });

  useEffect(() => {
    if (isActive !== false) {
      loadThemes();
    }
  }, [isActive, loadThemes]);

  useEffect(() => {
    const handleRefresh = () => {
      loadThemes();
    };
    window.addEventListener('ethernet:theme-changed', handleRefresh);
    window.addEventListener('ethernet:plugins-updated', handleRefresh);
    return () => {
      window.removeEventListener('ethernet:theme-changed', handleRefresh);
      window.removeEventListener('ethernet:plugins-updated', handleRefresh);
    };
  }, [loadThemes]);

  const resolveCurrentFullMod = (savedMod: any, wpInfo?: any) => {
    const winMod = (window as any).__ethernetMod || {};
    const cs = getComputedStyle(document.documentElement);
    const resolvedColors: Record<string, string> = {};
    for (const [k, fallbackVal] of Object.entries(ETH_DEFAULT_COLORS)) {
      const fromSaved = savedMod?.colors?.[k];
      const fromWin = winMod?.colors?.[k];
      const fromCss = cs.getPropertyValue(k).trim();
      resolvedColors[k] = fromSaved || fromWin || fromCss || fallbackVal;
    }
    const extraColors = { ...(winMod.colors || {}), ...(savedMod?.colors || {}) };
    for (const [k, v] of Object.entries(extraColors)) {
      if (v) resolvedColors[k] = String(v);
    }
    const rawMetaOwn = (resolvedColors['--color-message-meta-own'] || '').trim();
    if (!rawMetaOwn || /^(#4fae4e|rgb\(\s*79\s*,\s*174\s*,\s*78\s*\))$/i.test(rawMetaOwn)) {
      const csMeta = cs.getPropertyValue('--color-message-meta-own').trim();
      resolvedColors['--color-message-meta-own'] = resolvedColors['--color-text-meta-colored']
        || (csMeta && !/^(#4fae4e|rgb\(\s*79\s*,\s*174\s*,\s*78\s*\))$/i.test(csMeta) ? csMeta : 'rgba(255, 255, 255, 0.58)');
    }

    const wallpaperFile = savedMod?.wallpaperFile || winMod?.wallpaperFile || wpInfo?.file;
    const wallpaperKind = savedMod?.wallpaperKind || winMod?.wallpaperKind || wpInfo?.kind
      || (wallpaperFile && /\.(mp4|webm)$/i.test(wallpaperFile) ? 'video' : (wallpaperFile ? 'image' : undefined));
    const wallpaperOriginalPath = savedMod?.wallpaperOriginalPath || winMod?.wallpaperOriginalPath || wpInfo?.originalPath;

    return {
      ...winMod,
      ...savedMod,
      colors: resolvedColors,
      radii: savedMod?.radii || winMod?.radii || { ui: 16, topbar: 24, foldersSidebar: 24, messages: 16, buttons: 12, input: 24, avatars: 50 },
      blurStrength: savedMod?.blurStrength ?? winMod?.blurStrength ?? 20,
      blurGlare: savedMod?.blurGlare ?? winMod?.blurGlare ?? 40,
      blurRefraction: savedMod?.blurRefraction ?? winMod?.blurRefraction ?? 60,
      blurTargets: savedMod?.blurTargets || winMod?.blurTargets || { sidebar: true, header: true, bubbles: true, menus: true },
      animationDuration: savedMod?.animationDuration ?? winMod?.animationDuration ?? 350,
      animationCurve: savedMod?.animationCurve || winMod?.animationCurve || '0.03, 0.97, 0.19, 0.99',
      animationsDisabled: savedMod?.animationsDisabled ?? winMod?.animationsDisabled ?? false,
      ...(wallpaperFile ? { wallpaperFile, wallpaperKind, wallpaperOriginalPath } : {}),
    };
  };

  const handleSaveCurrentTheme = useLastCallback(async (name: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api) return;
    try {
      const cleanName = (name || '').trim().replace(/[^\w\u0400-\u04FF -]+/g, '').replace(/^-+|-+$/g, '')
        || getEthernetString(lang, 'EthernetDefaultThemeName');
      const savedMod = (await api.modGet()) || {};
      let activeWpInfo: any = undefined;
      try {
        const activeName = themes?.find((t) => t.active)?.rawName || '';
        const wpRes = await fetch(`/ethernet/wallpaper.json?theme=${encodeURIComponent(activeName)}`);
        if (wpRes.ok) {
          const d = await wpRes.json();
          if (d && d.file && !d.cleared) activeWpInfo = d;
        }
      } catch {}
      const fullMod = resolveCurrentFullMod(savedMod, activeWpInfo);
      const css = modToCss(fullMod, cleanName);
      const wpInfo = (fullMod.wallpaperFile) ? {
        file: fullMod.wallpaperFile,
        kind: fullMod.wallpaperKind || (/\.(mp4|webm)$/i.test(fullMod.wallpaperFile) ? 'video' : 'image'),
        slug: fullMod.wallpaperFile.replace(/\.[^.]+$/, ''),
        originalPath: fullMod.wallpaperOriginalPath,
      } : undefined;
      await api.modSet(fullMod);
      await api.themeSave(cleanName, css, wpInfo);
      await api.themeActivate(cleanName);
      if (loader?.applyTheme) {
        await loader.applyTheme(cleanName);
      }
    } catch (err) {
      console.error('[ethernet] save theme error', err);
    } finally {
      setIsSaveModalOpen(false);
      await loadThemes();
    }
  });

  const commitThemeImport = useLastCallback(async (
    themeName: string,
    parsed: ReturnType<typeof parseUniversalTheme>,
    pluginsToInstall: UniversalThemePlugin[],
    enablePlugins: boolean,
    safePluginIds?: Set<string>,
  ) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api) return;

    if (pluginsToInstall.length > 0 && api.pluginSave) {
      for (const plugin of pluginsToInstall) {
        try {
          const allowAutoEnable = !safePluginIds || safePluginIds.has(plugin.id);
          await api.pluginSave({
            id: plugin.id,
            name: plugin.name,
            version: plugin.version,
            author: plugin.author,
            description: plugin.description,
            icon: plugin.icon,
            code: plugin.code,
            permissions: plugin.permissions,
            themeDependency: themeName,
            requiredForTheme: themeName,
            enabled: enablePlugins && allowAutoEnable,
          });
        } catch (pluginErr) {
          console.warn('[ethernet] Failed to unbundle plugin for theme:', plugin.name, pluginErr);
        }
      }
      window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
    }

    await api.themeSave(themeName, parsed.css, parsed.wallpaper);
    const prevMod = (await api.modGet()) || {};
    const importedMod = normalizeThemeMod(parsed.mod || cssToMod(parsed.css || ''), prevMod);
    if (parsed.wallpaper?.file) {
      importedMod.wallpaperFile = parsed.wallpaper.file;
      importedMod.wallpaperKind = parsed.wallpaper.kind || 'image';
    }
    await api.modSet(importedMod);
    await api.themeActivate(themeName);
    if (loader?.applyTheme) await loader.applyTheme(themeName);
    await loadThemes();
  });

  const handleImportFile = useLastCallback(async () => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api) return;
    const picked = await api.pickFile('theme');
    if (!picked) return;
    const defaultName = picked.name.replace(/\.(css|eth|eth-theme|json)$/i, '')
      || getEthernetString(lang, 'EthernetDefaultThemeName');
    const parsed = parseUniversalTheme(picked.content, defaultName);
    const themeName = (parsed.name || defaultName).trim();

    // Инспектируем вложенные плагины до их сохранения/активации
    const safePlugins: UniversalThemePlugin[] = [];
    const allValidPlugins: UniversalThemePlugin[] = [];
    const dangerousNotices: string[] = [];

    if (parsed.plugins && parsed.plugins.length > 0) {
      for (const plugin of parsed.plugins) {
        if (api.pluginInspect) {
          try {
            const report = await api.pluginInspect({
              code: plugin.code,
              permissions: plugin.permissions,
              manifest: plugin,
            });
            if (!report.valid) {
              console.warn(`[ethernet:security] Rejected bundled plugin "${plugin.name}" during theme import:`, report.errors);
              continue;
            }
            allValidPlugins.push(plugin);
            if (report.hasDangerousPermissions) {
              dangerousNotices.push(`${plugin.name}: ${(report.dangerousPermissions || []).join(', ')}`);
            } else {
              safePlugins.push(plugin);
            }
            continue;
          } catch (err) {
            console.warn('[ethernet:security] Plugin inspection failed:', plugin.name, err);
          }
        }
        allValidPlugins.push(plugin);
      }
    }

    if (dangerousNotices.length > 0) {
      setPendingImport({
        themeName,
        parsed,
        dangerousSummary: dangerousNotices.join('; '),
        safePlugins,
        allValidPlugins,
      });
      return;
    }

    await commitThemeImport(themeName, parsed, allValidPlugins, true);
  });

  const handleExportActiveTheme = useLastCallback(async () => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api) return;
    const currentMod = (await api.modGet()) || {};
    const activeTheme = themes?.find((t) => t.active);
    const themeName = activeTheme
      ? (activeTheme.displayName || activeTheme.rawName || activeTheme.name.replace(/\.(css|eth|eth-theme|json)$/, ''))
      : 'default';
    const css = modToCss(currentMod, themeName);

    // Собираем плагины, привязанные к теме
    const allPlugins = api.pluginsList ? await api.pluginsList() : [];
    const themePlugins = allPlugins?.filter((p) => {
      const dep = p.themeDependency || p.requiredForTheme;
      return matchesThemeDependency(dep, themeName, activeTheme?.rawName, activeTheme?.name);
    }) || [];
    const bundledPlugins: UniversalThemePlugin[] = [];
    if (themePlugins.length > 0 && api.pluginRead) {
      for (const tp of themePlugins) {
        try {
          const { code, manifest } = await api.pluginRead(tp.id);
          const manifestObj = typeof manifest === 'string' ? JSON.parse(manifest) : (manifest || {});
          bundledPlugins.push({
            id: tp.id,
            name: tp.name,
            version: tp.version,
            author: tp.author,
            description: tp.description,
            icon: tp.icon,
            code,
            permissions: manifestObj.permissions || tp.permissions,
          });
        } catch {}
      }
    }

    const universalJson = buildUniversalThemeJson({
      name: themeName,
      version: activeTheme?.version || '1.0.0',
      author: activeTheme?.author || 'User',
      description: activeTheme?.description || '',
      icon: activeTheme?.icon,
      css,
      mod: currentMod,
      wallpaper: currentMod.wallpaperFile ? {
        file: currentMod.wallpaperFile,
        kind: currentMod.wallpaperKind || 'image',
        slug: currentMod.wallpaperFile.replace(/\.[^.]+$/, ''),
        originalPath: currentMod.wallpaperOriginalPath,
      } : undefined,
      plugins: bundledPlugins,
    });

    await api.saveFile({
      defaultName: `${themeName}.eth`,
      content: universalJson,
      ext: 'eth',
      filterName: 'Ethernet Package (*.eth, *.json)',
    });
  });

  const handleOpenEditor = useLastCallback(async (name?: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api) return;
    if (name) {
      setEditingName(name);
      setEditingCss(await api.themeRead(`${name}.css`));
    } else {
      const savedMod = (await api.modGet()) || {};
      const fullMod = resolveCurrentFullMod(savedMod);
      setEditingName('');
      setEditingCss(modToCss(fullMod, getEthernetString(lang, 'EthernetNewThemeDefaultName')));
    }
  });

  const handleSaveCss = useLastCallback(async (nameToSave: string, cssToSave: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api) return;
    const name = (nameToSave || '').trim().replace(/[^\w\u0400-\u04FF-]+/g, '-').replace(/^-+|-+$/g, '')
      || getEthernetString(lang, 'EthernetDefaultThemeName');
    await api.themeSave(name, cssToSave);
    const parsed = parseUniversalTheme(cssToSave, name);
    const prevMod = (await api.modGet()) || {};
    const parsedMod = normalizeThemeMod(parsed.mod || cssToMod(parsed.css || cssToSave), prevMod);
    await api.modSet(parsedMod);
    await api.themeActivate(name);
    if (loader?.applyTheme) await loader.applyTheme(name);
    await loadThemes();
    setEditingName(undefined);
  });

  const handleActivate = useLastCallback(async (theme: ThemeInfo) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api) return;
    const rawName = theme.rawName || theme.name.replace(/\.(css|eth|json|eth-theme)$/i, '');
    // Optimistic UI update: instantly move checkmark to selected theme
    setThemes((prev) => prev?.map((t) => ({ ...t, active: t.name === theme.name })));
    try {
      const liveOverride = document.getElementById('ethernet-live-color-override');
      if (liveOverride) liveOverride.remove();
      const liveRadiiOverride = document.getElementById('ethernet-live-radii-override');
      if (liveRadiiOverride) liveRadiiOverride.remove();

      // Очищаем инлайновые стили с document.documentElement, чтобы они не перебивали CSS новой темы
      const htmlStyle = document.documentElement.style;
      for (let i = htmlStyle.length - 1; i >= 0; i--) {
        const prop = htmlStyle[i];
        if (
          prop.startsWith('--color-')
          || prop.startsWith('--border-radius-')
          || prop.startsWith('--composer-')
          || prop === '--avatar-radius'
          || prop.startsWith('--blur-')
          || prop === '--theme-background-color'
          || prop === '--slide-transition'
          || prop === '--layer-transition'
          || prop.startsWith('--animation')
          || prop === '--animations-disabled'
        ) {
          htmlStyle.removeProperty(prop);
        }
      }

      let themeContent = '';
      if (api.themeRead) {
        const readCandidates = [theme.name, `${rawName}.css`, `${rawName}.eth`, `${rawName}.json`];
        for (const candidate of readCandidates) {
          if (!candidate) continue;
          try {
            themeContent = await api.themeRead(candidate);
            if (themeContent) break;
          } catch {}
        }
      }
      if (!themeContent) {
        try {
          const res = await fetch(`/ethernet/theme/${encodeURIComponent(rawName)}.css`);
          if (res.ok) themeContent = await res.text();
        } catch {}
      }

      const prevMod = (await api.modGet()) || {};
      let parsedMod: any = null;
      let wallpaperObj: any = null;
      if (themeContent) {
        const parsed = parseUniversalTheme(themeContent, rawName);
        const extractedMod = parsed.mod || cssToMod(parsed.css || themeContent);
        parsedMod = normalizeThemeMod(extractedMod, prevMod);
        if (parsed.wallpaper) {
          wallpaperObj = parsed.wallpaper;
          parsedMod.wallpaperFile = parsed.wallpaper.file;
          parsedMod.wallpaperKind = parsed.wallpaper.kind;
        }
      }

      if (!wallpaperObj) {
        try {
          const wpRes = await fetch(`/ethernet/wallpaper.json?theme=${encodeURIComponent(rawName)}`);
          if (wpRes.ok) {
            const data = await wpRes.json();
            if (data && data.file && !data.cleared) {
              wallpaperObj = data;
              if (parsedMod) {
                parsedMod.wallpaperFile = data.file;
                parsedMod.wallpaperKind = data.kind || 'image';
              }
            }
          }
        } catch {}
      }

      if (parsedMod) {
        await api.modSet(parsedMod);
      }
      await api.themeActivate(rawName);
      if (parsedMod) {
        await api.modSet(parsedMod);
      }
      if (loader?.applyTheme) await loader.applyTheme(rawName);

      if (!wallpaperObj || !wallpaperObj.file) {
        if (loader?.wallpaperClear) {
          loader.wallpaperClear();
        }
      }

      window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
    } catch (err) {
      console.error('[ethernet] activate error', err);
    } finally {
      await loadThemes();
    }
  });

  const handleActivateDefault = useLastCallback(async () => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api) return;
    // Optimistic UI update: uncheck all custom themes so default is active
    setThemes((prev) => prev?.map((t) => ({ ...t, active: false })));
    try {
      const liveOverride = document.getElementById('ethernet-live-color-override');
      if (liveOverride) liveOverride.remove();
      const liveRadiiOverride = document.getElementById('ethernet-live-radii-override');
      if (liveRadiiOverride) liveRadiiOverride.remove();

      const htmlStyle = document.documentElement.style;
      for (let i = htmlStyle.length - 1; i >= 0; i--) {
        const prop = htmlStyle[i];
        if (
          prop.startsWith('--color-')
          || prop.startsWith('--border-radius-')
          || prop.startsWith('--composer-')
          || prop === '--avatar-radius'
          || prop.startsWith('--blur-')
          || prop === '--theme-background-color'
          || prop === '--slide-transition'
          || prop === '--layer-transition'
          || prop.startsWith('--animation')
          || prop === '--animations-disabled'
        ) {
          htmlStyle.removeProperty(prop);
        }
      }

      await api.themeActivate(null);
      if (loader?.clearTheme) {
        await loader.clearTheme();
      }
      const defaultMod = (await api.modGet()) || {};
      const finalMod = buildDefaultThemeMod(defaultMod);
      await api.modSet(finalMod);
      if (loader?.applyMod) loader.applyMod(finalMod);

      if (api.wallpaperClear) {
        try { await api.wallpaperClear('default'); } catch {}
      }
      if (loader?.wallpaperClear) {
        loader.wallpaperClear();
      }

      window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
    } catch (err) {
      console.error('[ethernet] activate default error', err);
    } finally {
      await loadThemes();
    }
  });

  const handleDelete = useLastCallback(async () => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    const loader = window.ethernet || window.hermes;
    if (!api || !deletingName) {
      setDeletingName(undefined);
      return;
    }
    try {
      const rawName = deletingName.replace(/\.(css|eth|json|eth-theme)$/i, '');
      const isDeletingActive = themes?.some((t) => t.active && (t.name === deletingName || t.rawName === rawName));

      await api.themeDelete(deletingName);

      if (isDeletingActive) {
        await api.themeActivate(null);
        const defaultMod = (await api.modGet()) || {};
        const finalMod = buildDefaultThemeMod(defaultMod);
        await api.modSet(finalMod);
        if (loader?.clearTheme) {
          await loader.clearTheme();
        }
        if (loader?.wallpaperClear) {
          loader.wallpaperClear();
        }
        if (loader?.applyMod) loader.applyMod(finalMod);
      }
    } catch (err) {
      console.error('[ethernet] delete theme error', err);
    } finally {
      setDeletingName(undefined);
      await loadThemes();
      window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
    }
  });

  const isDefaultActive = !themes?.some((t) => t.active);

  return (
    <div className="settings-content custom-scroll">
      {themes === undefined ? (
        <Loading />
      ) : (
        <>
          {/* Верхняя карточка перехода в настройки темы */}
          <Island className={styles.topIsland}>
            <ListItem
              leftElement={<EthernetColoredIcon svg={asteriskIconSvg} color="rgb(36, 37, 207)" />}
              multiline
              narrow
              ripple
              onClick={openThemeEditor}
            >
              <span className="title">{getEthernetString(lang, 'EthernetThemeEditor')}</span>
              <span className="subtitle">{getEthernetString(lang, 'EthernetThemeEditorDesc')}</span>
            </ListItem>
          </Island>

          {/* Панель иконок-действий и список тем */}
          <Island className={styles.mainIsland}>
            <div className={styles.iconActions}>
              <button
                type="button"
                className={styles.actionBtn}
                onClick={() => {
                  setNewThemeName('');
                  setIsSaveModalOpen(true);
                }}
                title={getEthernetString(lang, 'EthernetSaveCurrentTheme')}
              >
                <Icon name="check-filled" className={styles.btnIcon} />
                <span>{getEthernetString(lang, 'EthernetActionSave')}</span>
              </button>
              <button
                type="button"
                className={styles.actionBtn}
                onClick={handleImportFile}
                title={getEthernetString(lang, 'EthernetImportCssFile')}
              >
                <Icon name="attach" className={styles.btnIcon} />
                <span>{getEthernetString(lang, 'EthernetActionImport')}</span>
              </button>
              <button
                type="button"
                className={styles.actionBtn}
                onClick={handleExportActiveTheme}
                title={getEthernetString(lang, 'EthernetExportTheme')}
              >
                <Icon name="download" className={styles.btnIcon} />
                <span>{getEthernetString(lang, 'EthernetActionExport')}</span>
              </button>
              <button
                type="button"
                className={styles.actionBtn}
                onClick={() => handleOpenEditor()}
                title={getEthernetString(lang, 'EthernetNewTheme')}
              >
                <Icon name="add" className={styles.btnIcon} />
                <span>{getEthernetString(lang, 'EthernetActionCreate')}</span>
              </button>
              <button
                type="button"
                className={styles.actionBtn}
                onClick={() => setIsDocsModalOpen(true)}
                title={getEthernetString(lang, 'EthernetActionDocs')}
              >
                <Icon name="help" className={styles.btnIcon} />
                <span>{getEthernetString(lang, 'EthernetActionDocs')}</span>
              </button>
            </div>

            <div className={styles.sectionHeader}>
              {getEthernetString(lang, 'EthernetThemeSelection')}
            </div>

            <div className={styles.list}>
              {/* Стандартная тема */}
              <ListItem
                key="__default__"
                leftElement={(
                  <div className={buildClassName('ListItem-main-icon', styles.defaultThemeIcon)}>
                    <Icon name="brush" className={styles.defaultIconGraphic} />
                  </div>
                )}
                rightElement={isDefaultActive ? <Icon name="check" className={styles.activeCheckIcon} /> : undefined}
                multiline
                narrow
                onClick={handleActivateDefault}
              >
                <span className="title">{getEthernetString(lang, 'EthernetThemeDefault')}</span>
                {isDefaultActive && <span className="subtitle">{getEthernetString(lang, 'EthernetThemeActive')}</span>}
              </ListItem>

              {/* Пользовательские и импортированные темы */}
              {themes.map((theme) => {
                const displayName = theme.displayName || theme.rawName || theme.name.replace(/\.(css|eth|eth-theme|json)$/, '');
                const formattedVer = formatVersion(theme.version);
                const hasCustomIcon = Boolean(theme.icon && isSvgIcon(theme.icon));
                const cleanSvg = hasCustomIcon ? sanitizeSvg(theme.icon!) : undefined;

                return (
                  <ListItem
                    key={theme.name}
                    leftElement={
                      cleanSvg ? (
                        <div
                          className={buildClassName('ListItem-main-icon', styles.customSvgIcon)}
                          dangerouslySetInnerHTML={{ __html: cleanSvg }}
                        />
                      ) : (
                        <div className={buildClassName('ListItem-main-icon', styles.defaultThemeIcon)}>
                          <Icon name="brush" className={styles.defaultIconGraphic} />
                        </div>
                      )
                    }
                    rightElement={theme.active ? <Icon name="check" className={styles.activeCheckIcon} /> : undefined}
                    multiline
                    narrow
                    withPortalForMenu
                    onClick={() => handleActivate(theme)}
                    contextActions={[{
                      title: getEthernetString(lang, 'EthernetEditInEditor'),
                      icon: 'brush',
                      handler: () => {
                        handleActivate(theme);
                        openThemeEditor();
                      },
                    }, {
                      title: getEthernetString(lang, 'EthernetExportUniversalEth'),
                      icon: 'download',
                      handler: async () => {
                        const api = window.ethernetDesktop || window.hermesDesktop;
                        if (!api) return;
                        const raw = await api.themeRead(theme.name);
                        const parsed = parseUniversalTheme(raw, displayName);
                        const allPlugins = api.pluginsList ? await api.pluginsList() : [];
                        const strippedName = theme.name.replace(/\.(css|eth|eth-theme|json)$/, '');
                        const themePlugins = allPlugins?.filter((p) => {
                          const dep = p.themeDependency || p.requiredForTheme;
                          return matchesThemeDependency(dep, displayName, theme.rawName, strippedName);
                        }) || [];
                        const bundledPlugins: UniversalThemePlugin[] = [];
                        if (themePlugins.length > 0 && api.pluginRead) {
                          for (const tp of themePlugins) {
                            try {
                              const { code, manifest } = await api.pluginRead(tp.id);
                              const manifestObj = typeof manifest === 'string' ? JSON.parse(manifest) : (manifest || {});
                              bundledPlugins.push({
                                id: tp.id,
                                name: tp.name,
                                version: tp.version,
                                author: tp.author,
                                description: tp.description,
                                icon: tp.icon,
                                code,
                                permissions: manifestObj.permissions || tp.permissions,
                              });
                            } catch {}
                          }
                        }
                        const universalJson = buildUniversalThemeJson({
                          name: displayName,
                          version: theme.version || parsed.version || '1.0.0',
                          author: theme.author || parsed.author || 'User',
                          description: theme.description || parsed.description || '',
                          icon: theme.icon || parsed.icon,
                          css: parsed.css,
                          mod: parsed.mod,
                          plugins: bundledPlugins.length > 0 ? bundledPlugins : parsed.plugins,
                        });
                        await api.saveFile({
                          defaultName: `${displayName}.eth`,
                          content: universalJson,
                          ext: 'eth',
                          filterName: 'Ethernet Package (*.eth, *.json)',
                        });
                      },
                    }, {
                      title: getEthernetString(lang, 'EthernetExportCss'),
                      icon: 'download',
                      handler: async () => {
                        const api = window.ethernetDesktop || window.hermesDesktop;
                        if (!api) return;
                        const css = await api.themeRead(theme.name);
                        await api.saveFile({
                          defaultName: `${displayName}.css`,
                          content: css,
                          ext: 'css',
                        });
                      },
                    }, {
                      title: getEthernetString(lang, 'EthernetEditCssCode'),
                      icon: 'edit',
                      handler: () => handleOpenEditor(displayName),
                    }, ...(theme.rawName !== 'eth' && theme.name !== 'eth.css' && theme.rawName !== 'default' ? [{
                      title: lang('Delete'),
                      icon: 'delete',
                      destructive: true,
                      handler: () => setDeletingName(theme.name),
                    }] : [])]}
                  >
                    <div className={styles.themeTitleRow}>
                      <span className="title">{displayName}</span>
                      {Boolean(theme.pluginsCount && theme.pluginsCount > 0) && (
                        <span
                          className={styles.pluginsBadge}
                          title={`${getEthernetString(lang, 'EthernetThemeIncludesPlugins')} ${theme.pluginsCount}`}
                        >
                          <Icon name="link" className={styles.pluginsBadgeIcon} />
                          <span>{theme.pluginsCount}</span>
                        </span>
                      )}
                    </div>
                    <span className="subtitle">
                      {theme.description ? `${theme.description} · ` : ''}
                      {theme.author ? `${getEthernetString(lang, 'EthernetByAuthor')} ${theme.author}` : ''}
                      {formattedVer ? (theme.author ? ` · ${formattedVer}` : formattedVer) : ''}
                      {theme.active && (
                        <span className={styles.activeText}>
                          {(theme.description || theme.author || formattedVer) ? ' · ' : ''}
                          {getEthernetString(lang, 'EthernetThemeActive')}
                        </span>
                      )}
                    </span>
                  </ListItem>
                );
              })}
            </div>
          </Island>

          {/* Ссылка на канал с темами */}
          <Island className={styles.bottomIsland}>
            <ListItem
              icon="channel"
              multiline
              narrow
              ripple
              onClick={openThemeChannel}
            >
              <span className="title">{getEthernetString(lang, 'EthernetThemeChannel')}</span>
              <span className="subtitle">{getEthernetString(lang, 'EthernetThemeChannelDesc')}</span>
            </ListItem>
          </Island>
        </>
      )}

      {/* Модальное окно "Сохранить текущую тему" */}
      <PromptDialog
        isOpen={isSaveModalOpen}
        title={getEthernetString(lang, 'EthernetSaveCurrentTheme')}
        placeholder={getEthernetString(lang, 'EthernetThemeName')}
        initialValue=""
        submitText={getEthernetString(lang, 'EthernetActionSave')}
        onClose={() => setIsSaveModalOpen(false)}
        onSubmit={handleSaveCurrentTheme}
      />

      {/* Модальное окно редактирования CSS темы */}
      <ThemeCssEditorModal
        isOpen={editingName !== undefined}
        themeName={editingName || ''}
        initialCss={editingCss}
        onClose={() => setEditingName(undefined)}
        onSave={handleSaveCss}
      />

      <ConfirmDialog
        isOpen={Boolean(deletingName)}
        onClose={() => setDeletingName(undefined)}
        text={getEthernetString(lang, 'EthernetDeleteThemeConfirm')}
        confirmHandler={handleDelete}
        confirmIsDestructive
      />

      <ConfirmDialog
        isOpen={Boolean(pendingImport)}
        onClose={() => {
          const item = pendingImport;
          setPendingImport(undefined);
          if (item) {
            // Импортируем саму тему и безопасные плагины, но опасные плагины не включаем
            commitThemeImport(item.themeName, item.parsed, item.safePlugins, true, new Set(item.safePlugins.map((p) => p.id)));
          }
        }}
        title={getEthernetString(lang, 'EthernetImportDangerousPluginsTitle')}
        text={pendingImport
          ? getEthernetString(lang, 'EthernetImportDangerousPluginsText')
            .replace('{theme}', pendingImport.themeName)
            .replace('{summary}', pendingImport.dangerousSummary)
          : ''}
        confirmLabel={getEthernetString(lang, 'EthernetImportWithPlugins')}
        confirmHandler={() => {
          const item = pendingImport;
          setPendingImport(undefined);
          if (item) {
            // Сохраняем все плагины, но плагины с опасными правами остаются отключенными до ручного включения пользователем
            commitThemeImport(item.themeName, item.parsed, item.allValidPlugins, true, new Set(item.safePlugins.map((p) => p.id)));
          }
        }}
        confirmIsDestructive
      />

      <DocumentationModal
        isOpen={isDocsModalOpen}
        onClose={() => setIsDocsModalOpen(false)}
        initialTab="themes"
      />
    </div>
  );
};

export default memo(SettingsEthernetThemes);
