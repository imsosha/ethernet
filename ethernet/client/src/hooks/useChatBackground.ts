import type { IThemeSettings, ThemeKey } from '../types';

import buildClassName from '../util/buildClassName';
import buildStyle from '../util/buildStyle';
import { buildWallpaperRenderModel, DEFAULT_PATTERN_INTENSITY_FACTOR } from '../util/wallpaper';
import useCustomBackground from './useCustomBackground';
import useGradientBackground from './useGradientBackground';

import backgroundStyles from '../styles/_patternBackground.module.scss';

type ChatBackgroundParams = {
  theme: ThemeKey;
  wallpaper: IThemeSettings;
  // Previews don't animate: draw the same gradient once on a 2D canvas instead of a live WebGL renderer.
  isStatic?: boolean;
};

// Shared chat-background rendering: resolves the active wallpaper (custom image, color, gradient or
// pattern — falling back to the built-in default) into the class names, CSS variables and gradient
// canvas that `Main` and the preview modals all render identically.
export default function useChatBackground({
  theme,
  wallpaper,
  isStatic,
}: ChatBackgroundParams) {
  const model = buildWallpaperRenderModel(theme, wallpaper);
  const hasGradient = !model.isImage && !model.isPattern && model.colors.length >= 2;
  const shouldSnapGradient = false;

  const customBackgroundValue = useCustomBackground(theme, model.customBackground, model.isPattern);
  // Entering masked mode snaps away bright transition frames; masked wallpapers still morph between each other
  const gradientCanvasRef = useGradientBackground(
    hasGradient ? model.colors : undefined, shouldSnapGradient, isStatic, model.backgroundRotation,
  );

  // A custom pattern renders once its mask blob or the previous pattern mask is ready. The built-in
  // default uses `pattern.svg` and is always ready.
  const isPatternVisible = model.isPattern && (model.isDefault || Boolean(customBackgroundValue));
  const patternIntensityOpacity = model.isPattern
    ? ((wallpaper.patternIntensityFactor ?? DEFAULT_PATTERN_INTENSITY_FACTOR) / 100) * 0.55
    : undefined;

  const backgroundClassNames = buildClassName(
    backgroundStyles.background,
    model.isImage && backgroundStyles.customBgImage,
    (model.baseColor || hasGradient) && backgroundStyles.customBgColor,
    isPatternVisible && backgroundStyles.withPattern,
    model.isImage && model.isBlurred && backgroundStyles.blurred,
  );

  // Set on the shared ancestor of the background and the content: `--pattern-color` is also read by
  // message bubbles, the rest by the background layer itself.
  const rootStyle = buildStyle(
    model.patternColor && `--pattern-color: ${model.patternColor}`,
    model.baseColor && `--theme-background-color: ${model.baseColor}`,
    model.isPattern && customBackgroundValue && `--custom-pattern: ${customBackgroundValue}`,
    patternIntensityOpacity !== undefined && `--pattern-intensity: ${patternIntensityOpacity.toFixed(3)}`,
  );

  const backgroundStyle = model.isImage && customBackgroundValue
    ? `--custom-background: ${customBackgroundValue}`
    : undefined;

  return {
    backgroundClassNames,
    rootStyle,
    backgroundStyle,
    gradientCanvasRef,
    hasGradient,
  };
}
