import {
  memo, useEffect, useMemo, useRef,
} from '../../../lib/teact/teact';
import { getActions, getGlobal, withGlobal } from '../../../global';

import type { ApiWallpaper } from '../../../api/types';
import type { IThemeSettings, ThemeKey } from '../../../types';

import { selectTheme, selectThemeValues } from '../../../global/selectors';
import { selectSharedSettings } from '../../../global/selectors/sharedState';
import { throttle } from '../../../util/schedulers';
import {
  buildThemeSettingsFromWallpaper, buildWallpaperRenderModel, clearEthernetCustomWallpaperOverlay,
  DEFAULT_PATTERN_INTENSITY_FACTOR, getWallpaperKey, isRenderableWallpaper,
} from '../../../util/wallpaper';
import { removeWallpaperBlobIfUnused } from '../../../util/wallpaperStorage';

import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';

import Island, { IslandTitle } from '../../gili/layout/Island';
import Loading from '../../ui/Loading';
import RangeSlider from '../../ui/RangeSlider';
import WallpaperTile from './WallpaperTile';

import './SettingsGeneralBackground.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type StateProps = {
  themeSettings?: IThemeSettings;
  loadedWallpapers?: ApiWallpaper[];
  theme: ThemeKey;
};

const runThrottled = throttle((cb) => cb(), 60000, true);

const SettingsGeneralBackground = ({
  isActive,
  onReset,
  themeSettings,
  loadedWallpapers,
  theme,
}: OwnProps & StateProps) => {
  const {
    loadWallpapers,
    setThemeSettings,
  } = getActions();

  const themeRef = useRef<ThemeKey>();
  const requestedWallpaperRef = useRef<ApiWallpaper>();
  themeRef.current = theme;
  // The persistent parent `Transition` requires throttling the API call across updates
  useEffect(() => {
    runThrottled(() => {
      loadWallpapers();
    });
  }, [loadWallpapers]);

  const getActiveWallpaperBackgrounds = useLastCallback(() => {
    const global = getGlobal();
    const selectedBackgrounds = Object.values(selectSharedSettings(global).themes)
      .map((settings) => settings?.background)
      .filter((background): background is string => Boolean(background));
    const requestedBackground = requestedWallpaperRef.current?.slug;

    return requestedBackground
      ? [...selectedBackgrounds, requestedBackground]
      : selectedBackgrounds;
  });

  const getPatternDedupeKey = (wallpaper: ApiWallpaper) => String(wallpaper.document?.id || wallpaper.slug);

  const handleWallPaperSelect = useLastCallback((wallpaper: ApiWallpaper) => {
    const requestedWallpaper = requestedWallpaperRef.current;
    if (!requestedWallpaper || getWallpaperKey(requestedWallpaper) !== getWallpaperKey(wallpaper)) {
      removeWallpaperBlobIfUnused(wallpaper.slug, getActiveWallpaperBackgrounds);
      return;
    }
    requestedWallpaperRef.current = undefined;
    clearEthernetCustomWallpaperOverlay();

    const currentTheme = themeRef.current!;
    setThemeSettings({ theme: currentTheme, ...buildThemeSettingsFromWallpaper(wallpaper) });
  });

  const handleWallpaperRequest = useLastCallback((wallpaper: ApiWallpaper) => {
    requestedWallpaperRef.current = wallpaper;
  });

  const handlePatternIntensityChange = useLastCallback((value: number) => {
    setThemeSettings({ theme: themeRef.current!, patternIntensityFactor: value });
  });

  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  // The intensity slider only applies to pattern wallpapers (custom or the built-in default)
  const isPatternBackground = buildWallpaperRenderModel(theme, themeSettings || {}).isPattern;
  const patternIntensityFactor = themeSettings?.patternIntensityFactor ?? DEFAULT_PATTERN_INTENSITY_FACTOR;
  const previewPatternOpacity = ((patternIntensityFactor / 100) * 0.55).toFixed(3);

  const visibleWallpapers = useMemo(() => {
    if (!loadedWallpapers) return undefined;

    const seenKeys = new Set<string>();
    return loadedWallpapers.filter((wallpaper) => {
      if (!wallpaper.isPattern || !wallpaper.document) return false;
      if (!isRenderableWallpaper(wallpaper)) return false;

      const key = String(wallpaper.document.id || wallpaper.slug);
      if (seenKeys.has(key)) return false;
      seenKeys.add(key);
      return true;
    });
  }, [loadedWallpapers]);

  return (
    <div className="SettingsGeneralBackground settings-content custom-scroll">
      <Island>
        <RangeSlider
          label={lang('BackgroundPatternIntensity')}
          value={patternIntensityFactor}
          disabled={!isPatternBackground}
          onChange={handlePatternIntensityChange}
        />
      </Island>

      <IslandTitle dir={lang.isRtl ? 'rtl' : undefined}>{lang('ChatBackgroundColorThemes')}</IslandTitle>

      {visibleWallpapers ? (
        <div
          className="settings-wallpapers"
          style={`--pattern-intensity: ${previewPatternOpacity}`}
        >
          {visibleWallpapers.map((wallpaper) => (
            <WallpaperTile
              key={getPatternDedupeKey(wallpaper)}
              wallpaper={wallpaper}
              isSelected={Boolean(themeSettings?.isPattern && themeSettings?.background === wallpaper.slug)}
              onRequest={handleWallpaperRequest}
              onClick={handleWallPaperSelect}
            />
          ))}
        </div>
      ) : (
        <Loading />
      )}
    </div>
  );
};

export default memo(withGlobal<OwnProps>(
  (global): Complete<StateProps> => {
    const theme = selectTheme(global);
    const themeSettings = selectThemeValues(global, theme);
    const { loadedWallpapers } = global.settings;

    return {
      themeSettings,
      loadedWallpapers,
      theme,
    };
  },
)(SettingsGeneralBackground));
