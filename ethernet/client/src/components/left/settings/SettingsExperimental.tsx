import type { FC } from '../../../lib/teact/teact';
import {
  memo, useEffect, useState,
} from '../../../lib/teact/teact';

import { getEthernetString } from '../../../util/ethernetLang';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';

import Island, { IslandTitle } from '../../gili/layout/Island';
import ListItem from '../../ui/ListItem';
import Switcher from '../../ui/Switcher';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type ExperimentalConfig = {
  ecoStickerFps: boolean;
  autoMemoryTrim: boolean;
  singleActiveVideo: boolean;
  privacyBlurOnUnfocus: boolean;
  disableBackdropBlur: boolean;
};

const DEFAULT_CONFIG: ExperimentalConfig = {
  ecoStickerFps: true,
  autoMemoryTrim: true,
  singleActiveVideo: true,
  privacyBlurOnUnfocus: false,
  disableBackdropBlur: false,
};

function readExperimentalConfig(): ExperimentalConfig {
  const api = (window as any).__ethernetExperimental;
  if (api?.get) {
    return { ...DEFAULT_CONFIG, ...api.get() };
  }
  try {
    const raw = localStorage.getItem('ethernet_experimental_v1');
    if (raw) {
      return { ...DEFAULT_CONFIG, ...JSON.parse(raw) };
    }
  } catch {}
  return { ...DEFAULT_CONFIG };
}

const SettingsExperimental: FC<OwnProps> = ({
  isActive,
  onReset,
}) => {
  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const [config, setConfig] = useState<ExperimentalConfig>(readExperimentalConfig);
  const [isInspectorOpen, setIsInspectorOpen] = useState<boolean>(
    () => Boolean((window as any).ethernet?.isDebugHudOpen?.()),
  );
  const [trimFeedback, setTrimFeedback] = useState<string | undefined>();

  useEffect(() => {
    const handleConfigChange = () => {
      setConfig(readExperimentalConfig());
    };
    const handleHudChange = (e: Event) => {
      const custom = e as CustomEvent<{ open: boolean }>;
      if (custom.detail && typeof custom.detail.open === 'boolean') {
        setIsInspectorOpen(custom.detail.open);
      } else {
        setIsInspectorOpen(Boolean((window as any).ethernet?.isDebugHudOpen?.()));
      }
    };

    window.addEventListener('ethernet:experimental-changed', handleConfigChange);
    window.addEventListener('ethernet:debug-hud-changed', handleHudChange);
    return () => {
      window.removeEventListener('ethernet:experimental-changed', handleConfigChange);
      window.removeEventListener('ethernet:debug-hud-changed', handleHudChange);
    };
  }, []);

  const updateExperimentalKey = useLastCallback((key: keyof ExperimentalConfig, value: boolean) => {
    const api = (window as any).__ethernetExperimental;
    if (api?.set) {
      api.set(key, value);
      setConfig(readExperimentalConfig());
    } else {
      const next = { ...config, [key]: value };
      setConfig(next);
      try {
        localStorage.setItem('ethernet_experimental_v1', JSON.stringify(next));
      } catch {}
    }
  });

  const handleToggleInspector = useLastCallback(() => {
    const toggleFn = (window as any).ethernet?.toggleDebug || (window as any).toggleDebug;
    if (typeof toggleFn === 'function') {
      toggleFn();
      setIsInspectorOpen(Boolean((window as any).ethernet?.isDebugHudOpen?.()));
    }
  });

  const handleTrimMemoryNow = useLastCallback(async () => {
    try {
      const purgeFn = (window as any).__ethernetPurgeMediaCache;
      if (typeof purgeFn === 'function') {
        purgeFn();
      }
      if (typeof (window as any).gc === 'function') {
        (window as any).gc();
      }
      const api = (window.ethernetDesktop || window.hermesDesktop) as any;
      if (api?.trimMemory) {
        await api.trimMemory();
      }
      let memInfo = getEthernetString(lang, 'EthernetExpTrimDone');
      if (api?.getProcessMemoryStats) {
        try {
          const stats = await api.getProcessMemoryStats();
          if (stats?.totalMb !== undefined) {
            memInfo = `${getEthernetString(lang, 'EthernetExpTrimDone')} · ${stats.totalMb} MB`;
          }
        } catch {}
      }
      setTrimFeedback(memInfo);
      setTimeout(() => setTrimFeedback(undefined), 3000);
    } catch {}
  });

  return (
    <div className="settings-content custom-scroll">
      <IslandTitle>{getEthernetString(lang, 'EthernetExpPerformanceTitle')}</IslandTitle>
      <Island>
        <ListItem
          icon="bug"
          multiline
          narrow
          onClick={handleToggleInspector}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpInspector')}
              checked={isInspectorOpen}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpInspector')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpInspectorDesc')}</span>
        </ListItem>

        <ListItem
          icon="animations"
          multiline
          narrow
          onClick={() => updateExperimentalKey('ecoStickerFps', !config.ecoStickerFps)}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpEcoStickers')}
              checked={config.ecoStickerFps}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpEcoStickers')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpEcoStickersDesc')}</span>
        </ListItem>

        <ListItem
          icon="play"
          multiline
          narrow
          onClick={() => updateExperimentalKey('singleActiveVideo', !config.singleActiveVideo)}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpSingleVideo')}
              checked={config.singleActiveVideo}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpSingleVideo')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpSingleVideoDesc')}</span>
        </ListItem>

        <ListItem
          icon="timer"
          multiline
          narrow
          onClick={() => updateExperimentalKey('autoMemoryTrim', !config.autoMemoryTrim)}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpAutoTrim')}
              checked={config.autoMemoryTrim}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpAutoTrim')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpAutoTrimDesc')}</span>
        </ListItem>

        <ListItem
          icon="delete"
          multiline={Boolean(trimFeedback)}
          narrow
          ripple
          onClick={handleTrimMemoryNow}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpTrimNow')}</span>
          {trimFeedback && <span className="subtitle color-primary">{trimFeedback}</span>}
        </ListItem>
      </Island>

      <IslandTitle>{getEthernetString(lang, 'EthernetExpPrivacyUiTitle')}</IslandTitle>
      <Island>
        <ListItem
          icon="eye-crossed"
          multiline
          narrow
          onClick={() => updateExperimentalKey('privacyBlurOnUnfocus', !config.privacyBlurOnUnfocus)}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpPrivacyBlur')}
              checked={config.privacyBlurOnUnfocus}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpPrivacyBlur')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpPrivacyBlurDesc')}</span>
        </ListItem>

        <ListItem
          icon="settings"
          multiline
          narrow
          onClick={() => updateExperimentalKey('disableBackdropBlur', !config.disableBackdropBlur)}
          rightElement={(
            <Switcher
              label={getEthernetString(lang, 'EthernetExpDisableBlur')}
              checked={config.disableBackdropBlur}
              inactive
            />
          )}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExpDisableBlur')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExpDisableBlurDesc')}</span>
        </ListItem>
      </Island>
    </div>
  );
};

export default memo(SettingsExperimental);
