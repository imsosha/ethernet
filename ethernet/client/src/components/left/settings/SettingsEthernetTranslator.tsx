import type { FC } from '../../../lib/teact/teact';
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from '../../../lib/teact/teact';
import { getActions, withGlobal } from '../../../global';

import type { AccountSettings } from '../../../types';
import { SettingsScreens } from '../../../types';

import { SUPPORTED_TRANSLATION_LANGUAGES } from '../../../config';
import { selectTranslationLanguage } from '../../../global/selectors';
import { selectSharedSettings } from '../../../global/selectors/sharedState';
import buildClassName from '../../../util/buildClassName';
import { getEthernetString } from '../../../util/ethernetLang';
import {
  type WhisperModelInfo,
  getTranscriberModels,
  unloadTranscriberEngine,
} from '../../../util/transcriber/localTranscriber';
import {
  type EthernetTranscriberSettings,
  type WhisperModelId,
  getTranscriberSettings,
  hydrateTranscriberSettingsFromDesktop,
  subscribeTranscriberSettings,
  updateTranscriberSettings,
} from '../../../util/transcriber/settings';
import {
  type TranslatorCatalogEntry,
  type TranslatorRuntimeState,
  getTranslatorCatalog,
  getTranslatorInstalledList,
  getTranslatorRuntimeState,
  normalizeLangCodeForTranslator,
  refreshWebView2TranslatorSupport,
  subscribeTranslatorRuntimeState,
  unloadTranslatorEngine,
} from '../../../util/translator/localTranslator';
import {
  type EthernetTranslatorSettings,
  type TranslatorProvider,
  getTranslatorSettings,
  hydrateTranslatorSettingsFromDesktop,
  subscribeTranslatorSettings,
  updateTranslatorSettings,
} from '../../../util/translator/settings';

import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';
import useOldLang from '../../../hooks/useOldLang';

import Icon from '../../common/icons/Icon';
import Island, { IslandTitle } from '../../gili/layout/Island';
import Button from '../../ui/Button';
import InputText from '../../ui/InputText';
import ListItem from '../../ui/ListItem';
import Loading from '../../ui/Loading';
import Switcher from '../../ui/Switcher';

import styles from './SettingsEthernetTranslator.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type StateProps = Pick<AccountSettings, 'doNotTranslate'> & {
  language: string;
  telegramTranslationLanguage: string;
};

const WHISPER_LANGUAGES: { code: string; iso: string }[] = [
  { code: 'russian', iso: 'ru' },
  { code: 'english', iso: 'en' },
  { code: 'ukrainian', iso: 'uk' },
  { code: 'german', iso: 'de' },
  { code: 'french', iso: 'fr' },
  { code: 'spanish', iso: 'es' },
  { code: 'italian', iso: 'it' },
  { code: 'portuguese', iso: 'pt' },
  { code: 'polish', iso: 'pl' },
  { code: 'turkish', iso: 'tr' },
  { code: 'japanese', iso: 'ja' },
  { code: 'chinese', iso: 'zh' },
  { code: 'korean', iso: 'ko' },
  { code: 'arabic', iso: 'ar' },
];

const WHISPER_LABEL_KEYS: Record<WhisperModelId, string> = {
  'whisper-tiny': 'EthernetTranscriberModelFast',
  'whisper-base': 'EthernetTranscriberModelBalanced',
  'whisper-small': 'EthernetTranscriberModelAccurate',
};

const POPULAR_PAIRS = new Set([
  'en-ru', 'ru-en',
  'en-uk', 'uk-en',
  'en-de', 'de-en',
  'en-fr', 'fr-en',
  'en-es', 'es-en',
  'en-it', 'it-en',
  'en-pt', 'pt-en',
  'en-pl', 'pl-en',
  'en-tr', 'tr-en',
  'en-ja', 'ja-en',
  'en-zh', 'zh-en',
]);

function formatMb(bytes: number): string {
  if (!bytes) return '0 MB';
  const mb = bytes / (1024 * 1024);
  return `${Math.round(mb)} MB`;
}

const SettingsEthernetTranslator: FC<OwnProps & StateProps> = ({
  isActive,
  doNotTranslate,
  language,
  telegramTranslationLanguage,
  onReset,
}) => {
  const { setSettingOption, openSettingsScreen, showNotification } = getActions();
  const lang = useLang();
  const oldLang = useOldLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const [settings, setSettings] = useState<EthernetTranslatorSettings>(() => getTranslatorSettings());
  const [runtime, setRuntime] = useState<TranslatorRuntimeState>(() => getTranslatorRuntimeState());
  const [catalog, setCatalog] = useState<TranslatorCatalogEntry[]>([]);
  const [installedTotalBytes, setInstalledTotalBytes] = useState<number>(0);
  const [isLoadingCatalog, setIsLoadingCatalog] = useState(false);
  const [catalogError, setCatalogError] = useState<string | undefined>();
  const [searchQuery, setSearchQuery] = useState('');
  const [downloadProgress, setDownloadProgress] = useState<Record<string, number>>({});

  const [transcriberSettings, setTranscriberSettings] = useState<EthernetTranscriberSettings>(
    () => getTranscriberSettings(),
  );
  const [whisperModels, setWhisperModels] = useState<WhisperModelInfo[]>([]);
  const [whisperProgress, setWhisperProgress] = useState<Record<string, number>>({});

  type DropdownKey = 'source' | 'target' | 'engine' | 'speechLang' | 'speechModel';
  const [openDropdown, setOpenDropdown] = useState<DropdownKey | undefined>(undefined);

  const toggleDropdown = useLastCallback((key: DropdownKey) => {
    setOpenDropdown((prev) => (prev === key ? undefined : key));
  });

  const closeDropdowns = useLastCallback(() => {
    setOpenDropdown(undefined);
  });

  const effectiveTargetLang = useMemo(() => (
    normalizeLangCodeForTranslator(settings.targetLanguage || telegramTranslationLanguage || language) || 'ru'
  ), [settings.targetLanguage, telegramTranslationLanguage, language]);

  const displayNames = useMemo(() => {
    try {
      return new Intl.DisplayNames([language || 'en'], { type: 'language' });
    } catch {
      return undefined;
    }
  }, [language]);

  const formatLangName = useCallback((code: string) => {
    const normalized = code === 'zh_hant' ? 'zh-Hant' : code;
    try {
      const name = displayNames?.of(normalized) || normalized;
      return name.charAt(0).toUpperCase() + name.slice(1);
    } catch {
      return normalized;
    }
  }, [displayNames]);

  const languageOptions = useMemo(() => {
    const seen = new Set<string>();
    const result: { code: string; label: string }[] = [];
    for (const rawCode of SUPPORTED_TRANSLATION_LANGUAGES) {
      const code = normalizeLangCodeForTranslator(rawCode);
      if (!code || seen.has(code)) continue;
      seen.add(code);
      result.push({ code, label: formatLangName(code) });
    }
    return result.sort((a, b) => a.label.localeCompare(b.label));
  }, [formatLangName]);

  const sourceLanguageOptions = useMemo(() => [
    { code: 'auto', label: getEthernetString(lang, 'EthernetTranslatorAutoDetect') },
    ...languageOptions,
  ], [lang, languageOptions]);

  const refreshModels = useCallback(async (forceRefresh = false) => {
    setIsLoadingCatalog(true);
    setCatalogError(undefined);
    try {
      const [items, summary] = await Promise.all([
        getTranslatorCatalog(forceRefresh),
        getTranslatorInstalledList(),
      ]);
      setCatalog(items);
      setInstalledTotalBytes(summary.totalBytes || 0);
      setDownloadProgress((prev) => {
        const installedPairs = new Set(items.filter((i) => i.installed).map((i) => i.pair));
        const next = { ...prev };
        let changed = false;
        for (const pair of Object.keys(next)) {
          if (installedPairs.has(pair)) {
            delete next[pair];
            changed = true;
          }
        }
        return changed ? next : prev;
      });
    } catch (err: any) {
      const errMsg = typeof err === 'string' ? err : err?.message;
      setCatalogError(errMsg || getEthernetString(lang, 'EthernetTranslatorCatalogError'));
    } finally {
      setIsLoadingCatalog(false);
    }
  }, [lang]);

  const refreshWhisperModels = useCallback(async () => {
    try {
      const summary = await getTranscriberModels();
      setWhisperModels(summary.models || []);
      setWhisperProgress((prev) => {
        const installedIds = new Set((summary.models || []).filter((m) => m.installed).map((m) => m.id));
        const next = { ...prev };
        let changed = false;
        for (const id of Object.keys(next)) {
          if (installedIds.has(id as WhisperModelId)) {
            delete next[id];
            changed = true;
          }
        }
        return changed ? next : prev;
      });
    } catch {
      // ignore desktop bridge errors
    }
  }, []);

  useEffect(() => {
    void hydrateTranslatorSettingsFromDesktop().then(setSettings);
    void hydrateTranscriberSettingsFromDesktop().then(setTranscriberSettings);
    const unsubSettings = subscribeTranslatorSettings(setSettings);
    const unsubRuntime = subscribeTranslatorRuntimeState(setRuntime);
    const unsubTranscriber = subscribeTranscriberSettings(setTranscriberSettings);

    const api = window.ethernetDesktop || window.hermesDesktop;
    const unsubProgress = api?.onTranslatorDownloadProgress?.((data) => {
      if (!data?.pair) return;
      setDownloadProgress((prev) => {
        if (data.percent >= 100) {
          const next = { ...prev };
          delete next[data.pair];
          return next;
        }
        return { ...prev, [data.pair]: data.percent };
      });
    });

    const unsubWhisperProgress = api?.onTranscriberDownloadProgress?.((data) => {
      if (!data?.model) return;
      setWhisperProgress((prev) => {
        if (data.percent >= 100) {
          const next = { ...prev };
          delete next[data.model];
          return next;
        }
        return { ...prev, [data.model]: data.percent };
      });
    });

    return () => {
      unsubSettings();
      unsubRuntime();
      unsubTranscriber();
      unsubProgress?.();
      unsubWhisperProgress?.();
    };
  }, []);

  useEffect(() => {
    if (isActive) {
      void refreshWebView2TranslatorSupport(settings.sourceLanguage, effectiveTargetLang);
    }
  }, [isActive, effectiveTargetLang, settings.sourceLanguage]);

  const showOfflineModels = settings.enabled && settings.provider === 'bergamot';

  useEffect(() => {
    if (isActive && showOfflineModels) {
      void refreshModels(false);
    }
  }, [isActive, showOfflineModels, refreshModels]);

  useEffect(() => {
    if (isActive && transcriberSettings.enabled) {
      void refreshWhisperModels();
    }
  }, [isActive, transcriberSettings.enabled, refreshWhisperModels]);

  const handleToggleEnabled = useLastCallback((next: boolean) => {
    void updateTranslatorSettings({
      enabled: next,
      translateMessages: next,
      translateChats: next,
    });
    setSettingOption({
      canTranslate: next,
      canTranslateChats: next,
    });
    if (!next) {
      void unloadTranslatorEngine();
    }
  });

  const handleSelectSourceLanguage = useLastCallback((code: string) => {
    closeDropdowns();
    void updateTranslatorSettings({ sourceLanguage: code });
    void refreshWebView2TranslatorSupport(code, effectiveTargetLang);
  });

  const handleSelectTargetLanguage = useLastCallback((code: string) => {
    closeDropdowns();
    const tgLangCode = code === 'zh_hant' ? 'zh-hant' : code;
    void updateTranslatorSettings({ targetLanguage: code });
    setSettingOption({ translationLanguage: tgLangCode });
    void refreshWebView2TranslatorSupport(settings.sourceLanguage, code);
  });

  const handleSelectProvider = useLastCallback((provider: TranslatorProvider, isDisabled?: boolean) => {
    if (isDisabled) return;
    closeDropdowns();
    void updateTranslatorSettings({ provider });
    if (provider === 'telegram') {
      void unloadTranslatorEngine();
    }
  });

  const handleOpenDoNotTranslate = useLastCallback(() => {
    (window as { __ethernetDoNotTranslateReturnToTranslator?: boolean })
      .__ethernetDoNotTranslateReturnToTranslator = true;
    openSettingsScreen({ screen: SettingsScreens.DoNotTranslate });
  });

  const handleDownloadPair = useLastCallback(async (pair: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api?.translatorDownloadPair) return;
    setDownloadProgress((prev) => ({ ...prev, [pair]: 0 }));
    try {
      await api.translatorDownloadPair(pair);
    } catch (err: any) {
      const errMsg = typeof err === 'string' ? err : err?.message;
      showNotification({ message: errMsg || getEthernetString(lang, 'EthernetTranslatorDownloadError') });
    } finally {
      setDownloadProgress((prev) => {
        const next = { ...prev };
        delete next[pair];
        return next;
      });
      await refreshModels(false);
    }
  });

  const handleDeletePair = useLastCallback(async (pair: string) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api?.translatorDeletePair) return;
    await unloadTranslatorEngine();
    await api.translatorDeletePair(pair);
    await refreshModels(false);
  });

  const handleClearAll = useLastCallback(async () => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api?.translatorClearAll) return;
    await unloadTranslatorEngine();
    await api.translatorClearAll();
    await refreshModels(false);
  });

  const handleToggleTranscriber = useLastCallback((next: boolean) => {
    void updateTranscriberSettings({ enabled: next });
    if (!next) {
      void unloadTranscriberEngine();
    }
  });

  const handleSelectSpeechLanguage = useLastCallback((languageCode: string) => {
    closeDropdowns();
    void updateTranscriberSettings({ language: languageCode });
  });

  const handleSelectWhisperModel = useLastCallback((model: WhisperModelId) => {
    closeDropdowns();
    if (transcriberSettings.model !== model) {
      void unloadTranscriberEngine();
      void updateTranscriberSettings({ model });
    }
  });

  const handleDownloadWhisperModel = useLastCallback(async (modelId: WhisperModelId) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api?.transcriberDownloadModel) return;
    setWhisperProgress((prev) => ({ ...prev, [modelId]: 0 }));
    try {
      await api.transcriberDownloadModel(modelId);
    } catch (err: any) {
      const errMsg = typeof err === 'string' ? err : err?.message;
      showNotification({ message: errMsg || getEthernetString(lang, 'EthernetTranscriberDownloadError') });
    } finally {
      setWhisperProgress((prev) => {
        const next = { ...prev };
        delete next[modelId];
        return next;
      });
      await refreshWhisperModels();
    }
  });

  const handleDeleteWhisperModel = useLastCallback(async (modelId: WhisperModelId) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api?.transcriberDeleteModel) return;
    await unloadTranscriberEngine();
    await api.transcriberDeleteModel(modelId);
    await refreshWhisperModels();
  });

  const doNotTranslateText = useMemo(() => {
    if (!doNotTranslate.length) return undefined;
    if (doNotTranslate.length === 1) {
      return formatLangName(doNotTranslate[0]);
    }
    return String(doNotTranslate.length);
  }, [doNotTranslate, formatLangName]);

  const filteredCatalog = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = catalog.filter((item) => {
      if (!q) return true;
      const fromName = formatLangName(item.fromLang).toLowerCase();
      const toName = formatLangName(item.toLang).toLowerCase();
      return item.pair.includes(q) || fromName.includes(q) || toName.includes(q);
    });

    return [...list].sort((a, b) => {
      if (a.installed !== b.installed) return a.installed ? -1 : 1;
      const aPop = POPULAR_PAIRS.has(a.pair);
      const bPop = POPULAR_PAIRS.has(b.pair);
      if (aPop !== bPop) return aPop ? -1 : 1;
      return a.pair.localeCompare(b.pair);
    });
  }, [catalog, formatLangName, searchQuery]);

  const providers: { id: TranslatorProvider; label: string; disabled?: boolean }[] = [
    { id: 'auto', label: getEthernetString(lang, 'EthernetTranslatorEngineAuto') },
    { id: 'bergamot', label: getEthernetString(lang, 'EthernetTranslatorEngineBergamot') },
    {
      id: 'webview2',
      label: getEthernetString(lang, 'EthernetTranslatorEngineWebView2'),
      disabled: !runtime.webview2Supported,
    },
    { id: 'telegram', label: getEthernetString(lang, 'EthernetTranslatorEngineTelegram') },
  ];

  const currentProviderLabel = providers.find((p) => p.id === settings.provider)?.label || providers[0].label;
  const currentSourceLabel = settings.sourceLanguage === 'auto'
    ? getEthernetString(lang, 'EthernetTranslatorAutoDetect')
    : formatLangName(settings.sourceLanguage);
  const currentTargetLabel = formatLangName(effectiveTargetLang);

  const selectedWhisperModel = whisperModels.find((m) => m.id === transcriberSettings.model) || whisperModels[0];
  const selectedWhisperLabelKey = WHISPER_LABEL_KEYS[transcriberSettings.model];
  const selectedWhisperSize = selectedWhisperModel
    ? formatMb(selectedWhisperModel.installed ? selectedWhisperModel.installedBytes : selectedWhisperModel.estimatedBytes)
    : '';
  const selectedWhisperProgress = whisperProgress[transcriberSettings.model];

  return (
    <div className="settings-content custom-scroll">
      <IslandTitle className={styles.islandHeaderTitle}>
        {getEthernetString(lang, 'EthernetTranslator')}
      </IslandTitle>
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => handleToggleEnabled(!settings.enabled)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranslatorEnableLocal')}</span>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="eth-translator-enabled"
              label={getEthernetString(lang, 'EthernetTranslatorEnableLocal')}
              checked={settings.enabled}
              onCheck={handleToggleEnabled}
              noAnimation
            />
          </div>
        </div>

        <div className={styles.row} onClick={() => toggleDropdown('source')}>
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranslatorSourceLang')}</span>
          <div className={styles.dropdownWrapper} onClick={(e) => e.stopPropagation()}>
            <button
              type="button"
              className={styles.valueSelectorBtn}
              onClick={() => toggleDropdown('source')}
            >
              <span>{currentSourceLabel}</span>
              <Icon name="down" className={buildClassName(styles.chevron, openDropdown === 'source' && styles.open)} />
            </button>
            {openDropdown === 'source' && (
              <>
                <div className={styles.dropdownBackdrop} onClick={closeDropdowns} />
                <div className={buildClassName(styles.menuDropdown, 'custom-scroll')}>
                  {sourceLanguageOptions.map((opt) => {
                    const isSelected = (settings.sourceLanguage || 'auto') === opt.code;
                    return (
                      <button
                        key={opt.code}
                        type="button"
                        className={buildClassName(styles.dropdownOption, isSelected && styles.active)}
                        onClick={() => handleSelectSourceLanguage(opt.code)}
                      >
                        <span>{opt.label}</span>
                        {isSelected && <Icon name="check" />}
                      </button>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        </div>

        <div className={styles.row} onClick={() => toggleDropdown('target')}>
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranslatorTargetLang')}</span>
          <div className={styles.dropdownWrapper} onClick={(e) => e.stopPropagation()}>
            <button
              type="button"
              className={styles.valueSelectorBtn}
              onClick={() => toggleDropdown('target')}
            >
              <span>{currentTargetLabel}</span>
              <Icon name="down" className={buildClassName(styles.chevron, openDropdown === 'target' && styles.open)} />
            </button>
            {openDropdown === 'target' && (
              <>
                <div className={styles.dropdownBackdrop} onClick={closeDropdowns} />
                <div className={buildClassName(styles.menuDropdown, 'custom-scroll')}>
                  {languageOptions.map((opt) => {
                    const isSelected = effectiveTargetLang === opt.code;
                    return (
                      <button
                        key={opt.code}
                        type="button"
                        className={buildClassName(styles.dropdownOption, isSelected && styles.active)}
                        onClick={() => handleSelectTargetLanguage(opt.code)}
                      >
                        <span>{opt.label}</span>
                        {isSelected && <Icon name="check" />}
                      </button>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        </div>

        <div className={styles.row} onClick={() => toggleDropdown('engine')}>
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranslatorEngineLabel')}</span>
          <div className={styles.dropdownWrapper} onClick={(e) => e.stopPropagation()}>
            <button
              type="button"
              className={styles.valueSelectorBtn}
              onClick={() => toggleDropdown('engine')}
            >
              <span>{currentProviderLabel}</span>
              <Icon name="down" className={buildClassName(styles.chevron, openDropdown === 'engine' && styles.open)} />
            </button>
            {openDropdown === 'engine' && (
              <>
                <div className={styles.dropdownBackdrop} onClick={closeDropdowns} />
                <div className={buildClassName(styles.menuDropdown, 'custom-scroll')}>
                  {providers.map((p) => {
                    const isSelected = settings.provider === p.id;
                    return (
                      <button
                        key={p.id}
                        type="button"
                        disabled={p.disabled}
                        className={buildClassName(
                          styles.dropdownOption,
                          isSelected && styles.active,
                          p.disabled && styles.disabled,
                        )}
                        onClick={() => handleSelectProvider(p.id, p.disabled)}
                      >
                        <span>{p.label}</span>
                        {isSelected && <Icon name="check" />}
                      </button>
                    );
                  })}
                </div>
              </>
            )}
          </div>
        </div>

        <ListItem narrow onClick={handleOpenDoNotTranslate}>
          {oldLang('DoNotTranslate')}
          {doNotTranslateText && <span className="settings-item__current-value">{doNotTranslateText}</span>}
        </ListItem>
      </Island>

      {showOfflineModels && (
        <>
          <IslandTitle className={styles.islandHeaderTitle}>
            {getEthernetString(lang, 'EthernetTranslatorPacksTitle')}
          </IslandTitle>
          <Island className={styles.sectionIsland}>
            <div className={styles.catalogToolbar}>
              <span className={styles.subtitleText}>{formatMb(installedTotalBytes)}</span>
              <div className={styles.toolbarActions}>
                <Button
                  round
                  size="tiny"
                  color="translucent"
                  onClick={() => void refreshModels(true)}
                  disabled={isLoadingCatalog}
                >
                  <Icon name="reload" />
                </Button>
                {installedTotalBytes > 0 && (
                  <Button
                    size="tiny"
                    color="danger"
                    isText
                    className={styles.clearBtn}
                    onClick={handleClearAll}
                  >
                    {getEthernetString(lang, 'EthernetTranslatorClearShort')}
                  </Button>
                )}
              </div>
            </div>

            <div className={styles.searchWrap}>
              <InputText
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.currentTarget.value)}
                placeholder={getEthernetString(lang, 'EthernetTranslatorSearchPlaceholder')}
              />
            </div>

            {isLoadingCatalog && !catalog.length ? (
              <Loading />
            ) : catalogError && !catalog.length ? (
              <div className={styles.emptyState}>{catalogError}</div>
            ) : !filteredCatalog.length ? (
              <div className={styles.emptyState}>{getEthernetString(lang, 'EthernetTranslatorEmptyModels')}</div>
            ) : (
              <div className={buildClassName(styles.modelsList, 'custom-scroll')}>
                {filteredCatalog.map((item) => {
                  const pct = downloadProgress[item.pair];
                  const isDownloading = pct !== undefined;
                  return (
                    <div key={item.pair} className={styles.modelRow}>
                      <div className={styles.titleWithSubtitle}>
                        <span className={styles.titleText}>
                          {formatLangName(item.fromLang)} → {formatLangName(item.toLang)}
                        </span>
                        <span className={styles.subtitleText}>
                          {formatMb(item.installed ? item.installedBytes : item.totalBytes)}
                        </span>
                      </div>
                      <div className={styles.modelActions}>
                        {isDownloading ? (
                          <div className={styles.progressWrap}>
                            <div className={styles.progressTrack}>
                              <div className={styles.progressFill} style={`width: ${pct}%`} />
                            </div>
                            <span className={styles.progressLabel}>{pct}%</span>
                          </div>
                        ) : item.installed ? (
                          <Button
                            round
                            size="tiny"
                            color="translucent"
                            ariaLabel={getEthernetString(lang, 'EthernetTranslatorDeleteModel')}
                            onClick={() => void handleDeletePair(item.pair)}
                          >
                            <Icon name="delete" />
                          </Button>
                        ) : (
                          <Button
                            size="tiny"
                            color="primary"
                            onClick={() => void handleDownloadPair(item.pair)}
                          >
                            {getEthernetString(lang, 'EthernetTranslatorDownload')}
                          </Button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </Island>
        </>
      )}

      <IslandTitle className={styles.islandHeaderTitle}>
        {getEthernetString(lang, 'EthernetTranscriberSectionTitle')}
      </IslandTitle>
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => handleToggleTranscriber(!transcriberSettings.enabled)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranscriberEnable')}</span>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="eth-transcriber-enabled"
              label={getEthernetString(lang, 'EthernetTranscriberEnable')}
              checked={transcriberSettings.enabled}
              onCheck={handleToggleTranscriber}
              noAnimation
            />
          </div>
        </div>

        {transcriberSettings.enabled && (
          <>
            <div className={styles.row} onClick={() => toggleDropdown('speechLang')}>
              <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranscriberLanguage')}</span>
              <div className={styles.dropdownWrapper} onClick={(e) => e.stopPropagation()}>
                <button
                  type="button"
                  className={styles.valueSelectorBtn}
                  onClick={() => toggleDropdown('speechLang')}
                >
                  <span>
                    {transcriberSettings.language === 'auto'
                      ? getEthernetString(lang, 'EthernetTranslatorAutoDetect')
                      : formatLangName(
                        WHISPER_LANGUAGES.find((l) => l.code === transcriberSettings.language)?.iso
                          || transcriberSettings.language,
                      )}
                  </span>
                  <Icon
                    name="down"
                    className={buildClassName(styles.chevron, openDropdown === 'speechLang' && styles.open)}
                  />
                </button>
                {openDropdown === 'speechLang' && (
                  <>
                    <div className={styles.dropdownBackdrop} onClick={closeDropdowns} />
                    <div className={buildClassName(styles.menuDropdown, 'custom-scroll')}>
                      {[
                        { code: 'auto', label: getEthernetString(lang, 'EthernetTranslatorAutoDetect') },
                        ...WHISPER_LANGUAGES.map((l) => ({ code: l.code, label: formatLangName(l.iso) })),
                      ].map((opt) => {
                        const isSelected = (transcriberSettings.language || 'auto') === opt.code;
                        return (
                          <button
                            key={opt.code}
                            type="button"
                            className={buildClassName(styles.dropdownOption, isSelected && styles.active)}
                            onClick={() => handleSelectSpeechLanguage(opt.code)}
                          >
                            <span>{opt.label}</span>
                            {isSelected && <Icon name="check" />}
                          </button>
                        );
                      })}
                    </div>
                  </>
                )}
              </div>
            </div>

            <div className={styles.row} onClick={() => toggleDropdown('speechModel')}>
              <span className={styles.titleText}>{getEthernetString(lang, 'EthernetTranscriberModelLabel')}</span>
              <div className={styles.dropdownWrapper} onClick={(e) => e.stopPropagation()}>
                <button
                  type="button"
                  className={styles.valueSelectorBtn}
                  onClick={() => toggleDropdown('speechModel')}
                >
                  <span>{getEthernetString(lang, selectedWhisperLabelKey)}</span>
                  <Icon
                    name="down"
                    className={buildClassName(styles.chevron, openDropdown === 'speechModel' && styles.open)}
                  />
                </button>
                {openDropdown === 'speechModel' && (
                  <>
                    <div className={styles.dropdownBackdrop} onClick={closeDropdowns} />
                    <div className={buildClassName(styles.menuDropdown, 'custom-scroll')}>
                      {whisperModels.map((model) => {
                        const isSelected = transcriberSettings.model === model.id;
                        const labelKey = WHISPER_LABEL_KEYS[model.id];
                        const sz = formatMb(model.installed ? model.installedBytes : model.estimatedBytes);
                        return (
                          <button
                            key={model.id}
                            type="button"
                            className={buildClassName(styles.dropdownOption, isSelected && styles.active)}
                            onClick={() => handleSelectWhisperModel(model.id)}
                          >
                            <span>{`${getEthernetString(lang, labelKey)} · ${sz}`}</span>
                            {isSelected && <Icon name="check" />}
                          </button>
                        );
                      })}
                    </div>
                  </>
                )}
              </div>
            </div>

            {selectedWhisperModel && (
              <div className={buildClassName(styles.row, styles.staticRow)}>
                <span className={styles.subtitleText}>
                  {selectedWhisperModel.installed
                    ? `${getEthernetString(lang, 'EthernetTranscriberStatusInstalled')} · ${selectedWhisperSize}`
                    : `${getEthernetString(lang, 'EthernetTranscriberStatusNotInstalled')} · ${selectedWhisperSize}`}
                </span>
                <div className={styles.modelActions}>
                  {selectedWhisperProgress !== undefined ? (
                    <div className={styles.progressWrap}>
                      <div className={styles.progressTrack}>
                        <div className={styles.progressFill} style={`width: ${selectedWhisperProgress}%`} />
                      </div>
                      <span className={styles.progressLabel}>{selectedWhisperProgress}%</span>
                    </div>
                  ) : selectedWhisperModel.installed ? (
                    <Button
                      round
                      size="tiny"
                      color="translucent"
                      ariaLabel={getEthernetString(lang, 'EthernetTranslatorDeleteModel')}
                      onClick={() => void handleDeleteWhisperModel(selectedWhisperModel.id)}
                    >
                      <Icon name="delete" />
                    </Button>
                  ) : (
                    <Button
                      size="tiny"
                      color="primary"
                      onClick={() => void handleDownloadWhisperModel(selectedWhisperModel.id)}
                    >
                      {getEthernetString(lang, 'EthernetTranslatorDownload')}
                    </Button>
                  )}
                </div>
              </div>
            )}
          </>
        )}
      </Island>
    </div>
  );
};

export default memo(withGlobal<OwnProps>(
  (global): Complete<StateProps> => {
    const { doNotTranslate } = global.settings.byKey;
    const { language } = selectSharedSettings(global);
    const telegramTranslationLanguage = selectTranslationLanguage(global);
    return {
      doNotTranslate,
      language,
      telegramTranslationLanguage,
    };
  },
)(SettingsEthernetTranslator));
