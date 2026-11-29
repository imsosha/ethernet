import type { FC } from '../../../lib/teact/teact';
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from '../../../lib/teact/teact';
import { getGlobal, setGlobal } from '../../../global';

import buildClassName from '../../../util/buildClassName';
import { getEthernetString } from '../../../util/ethernetLang';
import {
  type GhostSettings,
  type GhostStorage,
  type SendWithoutSoundOption,
  getGhostStorage,
  saveGhostStorage,
  subscribeGhostStorage,
} from '../../../util/ghostMode';
import {
  type PrivacyEffectMode,
  type PrivacySettings,
  type PrivacyTargets,
  getPrivacySettings,
  savePrivacySettings,
  subscribePrivacySettings,
} from '../../../util/privacyMode';
import { getAccountsInfo } from '../../../util/multiaccount';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';

import sparksWithoutBackdropRaw from '../../../assets/sparks-without-backdrop.svg?raw';
import Island, { IslandTitle } from '../../gili/layout/Island';
import Icon from '../../common/icons/Icon';
import Checkbox from '../../ui/Checkbox';
import Switcher from '../../ui/Switcher';

import styles from './SettingsEthernetFunctions.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type AccountItemData = {
  id: string;
  name: string;
  avatarUri?: string;
  isGlobal?: boolean;
};

const SOUND_OPTIONS: { value: SendWithoutSoundOption; langKey: string }[] = [
  { value: 'never', langKey: 'SoundNever' },
  { value: 'always', langKey: 'SoundAlways' },
  { value: 'groups_only', langKey: 'SoundGroupsOnly' },
];

const SettingsEthernetFunctions: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const [ghostStorage, setGhostStorageState] = useState<GhostStorage>(() => getGhostStorage());
  const [privacySettings, setPrivacySettingsState] = useState<PrivacySettings>(() => getPrivacySettings());
  const [selectedAccountId, setSelectedAccountId] = useState<string>('global');
  const [isDropdownOpen, setIsDropdownOpen] = useState<boolean>(false);
  const [isExpanded, setIsExpanded] = useState<boolean>(true);
  const [isPrivacyExpanded, setIsPrivacyExpanded] = useState<boolean>(true);
  const [isSoundDropdownOpen, setIsSoundDropdownOpen] = useState<boolean>(false);

  useEffect(() => {
    const unsubGhost = subscribeGhostStorage((storage) => {
      setGhostStorageState({ ...storage });
    });
    const unsubPrivacy = subscribePrivacySettings((nextPrivacy) => {
      setPrivacySettingsState({
        ...nextPrivacy,
        targets: { ...nextPrivacy.targets },
      });
    });
    return () => {
      unsubGhost();
      unsubPrivacy();
    };
  }, []);

  // Accounts list
  const accountList = useMemo<AccountItemData[]>(() => {
    const list: AccountItemData[] = [
      {
        id: 'global',
        name: getEthernetString(lang, 'GhostGlobalSettings'),
        isGlobal: true,
      },
    ];

    const accountsMap = getAccountsInfo();
    const globalState = getGlobal();
    const seenIds = new Set<string>();

    Object.values(accountsMap).forEach((acc) => {
      if (acc.userId && !seenIds.has(acc.userId)) {
        seenIds.add(acc.userId);
        const name = [acc.firstName, acc.lastName].filter(Boolean).join(' ') || acc.phone || `Account ${acc.userId}`;
        list.push({
          id: acc.userId,
          name,
          avatarUri: acc.avatarUri,
        });
      }
    });

    if (globalState.currentUserId && !seenIds.has(globalState.currentUserId)) {
      const currentUser = globalState.users?.byId?.[globalState.currentUserId];
      const name = currentUser
        ? [currentUser.firstName, currentUser.lastName].filter(Boolean).join(' ') || currentUser.phoneNumber || 'Current Account'
        : 'Current Account';
      list.push({
        id: globalState.currentUserId,
        name,
      });
    }

    return list;
  }, [lang]);

  const selectedAccount = useMemo(() => {
    return accountList.find((a) => a.id === selectedAccountId) || accountList[0];
  }, [accountList, selectedAccountId]);

  const activeSettings = useMemo<GhostSettings>(() => {
    if (selectedAccountId === 'global') {
      return ghostStorage.global;
    }
    return ghostStorage.accounts[selectedAccountId] || { ...ghostStorage.global };
  }, [ghostStorage, selectedAccountId]);

  const updateSetting = useCallback((key: keyof GhostSettings, value: any) => {
    const nextSettings: GhostSettings = {
      ...activeSettings,
      [key]: value,
    };

    if (selectedAccountId === 'global') {
      saveGhostStorage({
        ...ghostStorage,
        global: nextSettings,
      });
    } else {
      saveGhostStorage({
        ...ghostStorage,
        accounts: {
          ...ghostStorage.accounts,
          [selectedAccountId]: nextSettings,
        },
      });
    }

    if (key === 'disableAds') {
      const global = getGlobal();
      setGlobal({
        ...global,
        messages: {
          ...global.messages,
          sponsoredByChatId: {},
        },
      });
    }
  }, [activeSettings, ghostStorage, selectedAccountId]);

  const toggleMaster = useCallback((e?: React.MouseEvent) => {
    e?.stopPropagation();
    updateSetting('enabled', !activeSettings.enabled);
  }, [activeSettings.enabled, updateSetting]);

  const activeCount = useMemo(() => {
    return [
      activeSettings.dontReadMessages,
      activeSettings.dontReadStories,
      activeSettings.dontSendOnline,
      activeSettings.dontSendTyping,
      activeSettings.autoOffline,
    ].filter(Boolean).length;
  }, [activeSettings]);

  const handleSelectAccount = (id: string) => {
    setSelectedAccountId(id);
    setIsDropdownOpen(false);
  };

  const currentSoundOptionLabel = useMemo(() => {
    const opt = SOUND_OPTIONS.find((s) => s.value === activeSettings.sendWithoutSound) || SOUND_OPTIONS[0];
    return getEthernetString(lang, opt.langKey);
  }, [activeSettings.sendWithoutSound, lang]);

  const privacyActiveTargetsCount = useMemo(() => {
    return Object.values(privacySettings.targets).filter(Boolean).length;
  }, [privacySettings.targets]);

  const updatePrivacyField = useCallback(<K extends keyof PrivacySettings>(key: K, value: PrivacySettings[K]) => {
    savePrivacySettings({
      ...privacySettings,
      [key]: value,
    });
  }, [privacySettings]);

  const togglePrivacyTarget = useCallback((targetKey: keyof PrivacyTargets) => {
    savePrivacySettings({
      ...privacySettings,
      targets: {
        ...privacySettings.targets,
        [targetKey]: !privacySettings.targets[targetKey],
      },
    });
  }, [privacySettings]);

  return (
    <div className="settings-content custom-scroll">
      {/* 1. GENERAL APP SETTINGS (ADS) */}
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updateSetting('disableAds', !activeSettings.disableAds)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetDisableAds')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="disable-ads-switch"
              label={getEthernetString(lang, 'EthernetDisableAds')}
              checked={activeSettings.disableAds}
              onCheck={(checked) => updateSetting('disableAds', checked)}
            />
          </div>
        </div>
      </Island>

      {/* 2. NOTIFICATIONS CARD */}
      <IslandTitle className={styles.islandHeaderTitle}>
        {getEthernetString(lang, 'EthernetNotifications')}
      </IslandTitle>
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updateSetting('disableAllNotifications', !activeSettings.disableAllNotifications)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'EthernetDisableAllNotifications')}</span>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="disable-all-notifications-switch"
              label={getEthernetString(lang, 'EthernetDisableAllNotifications')}
              checked={Boolean(activeSettings.disableAllNotifications)}
              onCheck={(checked) => updateSetting('disableAllNotifications', checked)}
            />
          </div>
        </div>

        <div
          className={styles.row}
          onClick={() => {
            const nextVal = !activeSettings.useNativeNotifications;
            updateSetting('useNativeNotifications', nextVal);
            if (nextVal && window.ethernetDesktop?.showNotification) {
              window.ethernetDesktop.showNotification({
                title: 'Ethernet',
                body: getEthernetString(lang, 'EthernetNativeNotificationsTest'),
                isNative: true,
                time: new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
              });
            }
          }}
        >
          <div className={styles.titleWithSubtitle}>
            <span className={styles.titleText}>{getEthernetString(lang, 'EthernetNativeNotifications')}</span>
            <span className={styles.subtitleText}>{getEthernetString(lang, 'EthernetNativeNotificationsDesc')}</span>
          </div>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="use-native-notifications-switch"
              label={getEthernetString(lang, 'EthernetNativeNotifications')}
              checked={Boolean(activeSettings.useNativeNotifications)}
              onCheck={(checked) => {
                updateSetting('useNativeNotifications', checked);
                if (checked && window.ethernetDesktop?.showNotification) {
                  window.ethernetDesktop.showNotification({
                    title: 'Ethernet',
                    body: getEthernetString(lang, 'EthernetNativeNotificationsTest'),
                    isNative: true,
                    time: new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
                  });
                }
              }}
            />
          </div>
        </div>
      </Island>

      {/* 3. SPY FUNCTIONS (GHOST MODE) */}
      <IslandTitle className={styles.islandHeaderTitle}>
        {getEthernetString(lang, 'SpyEssentials')}
      </IslandTitle>
      <Island className={styles.sectionIsland}>
        {/* Top Header Row: Ghost Mode Title & Accordion on Left, Global Selector & Master Switch on Right */}
        <div className={styles.row}>
          <div
            className={styles.titleGroup}
            onClick={() => setIsExpanded(!isExpanded)}
          >
            <span className={styles.titleText}>{getEthernetString(lang, 'GhostMode')}</span>
            <span className={styles.counterBadge}>{activeCount}/5</span>
            <Icon
              name="down"
              className={buildClassName(styles.chevron, isExpanded && styles.open)}
            />
          </div>

          <div className={styles.headerRight}>
            <div className={styles.dropdownWrapper}>
              <button
                type="button"
                className={styles.dropdownTriggerBtn}
                onClick={() => setIsDropdownOpen(!isDropdownOpen)}
              >
                <span>{selectedAccount.name}</span>
                <Icon
                  name="down"
                  className={buildClassName(styles.chevron, isDropdownOpen && styles.open)}
                />
              </button>

              {isDropdownOpen && (
                <>
                  <div
                    className={styles.dropdownBackdrop}
                    onClick={() => setIsDropdownOpen(false)}
                  />
                  <div className={styles.menuDropdown}>
                    {accountList.map((acc) => (
                      <button
                        key={acc.id}
                        type="button"
                        className={buildClassName(styles.accountItem, acc.id === selectedAccountId && styles.active)}
                        onClick={() => handleSelectAccount(acc.id)}
                      >
                        <div className={buildClassName(styles.accountIcon, acc.isGlobal && styles.globalIcon)}>
                          {acc.isGlobal ? (
                            <span className={styles.sparksIcon} dangerouslySetInnerHTML={{ __html: sparksWithoutBackdropRaw }} />
                          ) : acc.avatarUri ? (
                            <img src={acc.avatarUri} alt="" />
                          ) : (
                            <span>{acc.name.charAt(0).toUpperCase()}</span>
                          )}
                        </div>
                        <span className={styles.accountName}>{acc.name}</span>
                        {acc.id === selectedAccountId && <span className={styles.checkMark}>✓</span>}
                      </button>
                    ))}
                  </div>
                </>
              )}
            </div>

            <div className={styles.switcherWrapper} onClick={toggleMaster}>
              <Switcher
                id="ghost-master-switch"
                label={getEthernetString(lang, 'GhostMode')}
                checked={activeSettings.enabled}
                onCheck={(checked) => updateSetting('enabled', checked)}
              />
            </div>
          </div>
        </div>

        {/* Collapsible Sub-Options */}
        {isExpanded && (
          <div className={styles.subOptionsContainer}>
            <div
              className={styles.checkboxRow}
              onClick={() => updateSetting('dontReadMessages', !activeSettings.dontReadMessages)}
            >
              <Checkbox
                checked={activeSettings.dontReadMessages}
                label={getEthernetString(lang, 'GhostDontReadMessages')}
                onChange={() => {}}
              />
            </div>

            <div
              className={styles.checkboxRow}
              onClick={() => updateSetting('dontReadStories', !activeSettings.dontReadStories)}
            >
              <Checkbox
                checked={activeSettings.dontReadStories}
                label={getEthernetString(lang, 'GhostDontReadStories')}
                onChange={() => {}}
              />
            </div>

            <div
              className={styles.checkboxRow}
              onClick={() => updateSetting('dontSendOnline', !activeSettings.dontSendOnline)}
            >
              <Checkbox
                checked={activeSettings.dontSendOnline}
                label={getEthernetString(lang, 'GhostDontSendOnline')}
                onChange={() => {}}
              />
            </div>

            <div
              className={styles.checkboxRow}
              onClick={() => updateSetting('dontSendTyping', !activeSettings.dontSendTyping)}
            >
              <Checkbox
                checked={activeSettings.dontSendTyping}
                label={getEthernetString(lang, 'GhostDontSendTyping')}
                onChange={() => {}}
              />
            </div>

            <div
              className={styles.checkboxRow}
              onClick={() => updateSetting('autoOffline', !activeSettings.autoOffline)}
            >
              <Checkbox
                checked={activeSettings.autoOffline}
                label={getEthernetString(lang, 'GhostGoOfflineAuto')}
                onChange={() => {}}
              />
            </div>
          </div>
        )}

        {/* Read on Interact */}
        <div
          className={styles.row}
          onClick={() => updateSetting('readOnInteract', !activeSettings.readOnInteract)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'GhostReadOnInteract')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="read-on-interact-switch"
              label={getEthernetString(lang, 'GhostReadOnInteract')}
              checked={activeSettings.readOnInteract}
              onCheck={(checked) => updateSetting('readOnInteract', checked)}
            />
          </div>
        </div>
      </Island>

      {/* 3. SCHEDULE & SOUND CARD */}
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updateSetting('scheduleMessages', !activeSettings.scheduleMessages)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'GhostScheduleMessages')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="schedule-messages-switch"
              label={getEthernetString(lang, 'GhostScheduleMessages')}
              checked={activeSettings.scheduleMessages}
              onCheck={(checked) => updateSetting('scheduleMessages', checked)}
            />
          </div>
        </div>

        <div className={styles.row}>
          <span className={styles.titleText}>{getEthernetString(lang, 'GhostSendWithoutSound')}</span>

          <div className={styles.dropdownWrapper}>
            <button
              type="button"
              className={styles.valueSelectorBtn}
              onClick={() => setIsSoundDropdownOpen(!isSoundDropdownOpen)}
            >
              <span>{currentSoundOptionLabel}</span>
              <Icon
                name="down"
                className={buildClassName(styles.chevron, isSoundDropdownOpen && styles.open)}
              />
            </button>

            {isSoundDropdownOpen && (
              <>
                <div
                  className={styles.dropdownBackdrop}
                  onClick={() => setIsSoundDropdownOpen(false)}
                />
                <div className={styles.menuDropdown}>
                  {SOUND_OPTIONS.map((opt) => (
                    <button
                      key={opt.value}
                      type="button"
                      className={buildClassName(
                        styles.accountItem,
                        activeSettings.sendWithoutSound === opt.value && styles.active,
                      )}
                      onClick={() => {
                        updateSetting('sendWithoutSound', opt.value);
                        setIsSoundDropdownOpen(false);
                      }}
                    >
                      <span className={styles.accountName}>{getEthernetString(lang, opt.langKey)}</span>
                      {activeSettings.sendWithoutSound === opt.value && <span className={styles.checkMark}>✓</span>}
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
        </div>
      </Island>

      {/* Save Deleted / Edits History Card */}
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updateSetting('saveDeletedMessages', !activeSettings.saveDeletedMessages)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'SpySaveDeletedMessages')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="save-deleted-messages-switch"
              label={getEthernetString(lang, 'SpySaveDeletedMessages')}
              checked={activeSettings.saveDeletedMessages}
              onCheck={(checked) => updateSetting('saveDeletedMessages', checked)}
            />
          </div>
        </div>

        <div
          className={styles.row}
          onClick={() => updateSetting('saveEditsHistory', !activeSettings.saveEditsHistory)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'SpySaveEditsHistory')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="save-edits-history-switch"
              label={getEthernetString(lang, 'SpySaveEditsHistory')}
              checked={activeSettings.saveEditsHistory}
              onCheck={(checked) => updateSetting('saveEditsHistory', checked)}
            />
          </div>
        </div>

        <div
          className={styles.row}
          onClick={() => updateSetting('saveInBotDialogs', !activeSettings.saveInBotDialogs)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'SpySaveInBotDialogs')}</span>
          <div className={styles.switcherWrapper}>
            <Switcher
              id="save-in-bot-dialogs-switch"
              label={getEthernetString(lang, 'SpySaveInBotDialogs')}
              checked={activeSettings.saveInBotDialogs}
              onCheck={(checked) => updateSetting('saveInBotDialogs', checked)}
            />
          </div>
        </div>
      </Island>

      {/* 4. PRIVACY MODE (UNDER GHOST ESSENTIALS) */}
      <IslandTitle className={styles.islandHeaderTitle}>
        {getEthernetString(lang, 'PrivacyModeSection')}
      </IslandTitle>
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updatePrivacyField('enabled', !privacySettings.enabled)}
        >
          <div
            className={styles.titleGroup}
            onClick={(e) => {
              e.stopPropagation();
              setIsPrivacyExpanded(!isPrivacyExpanded);
            }}
          >
            <div className={styles.titleWithSubtitle}>
              <div className={styles.titleGroup}>
                <span className={styles.titleText}>{getEthernetString(lang, 'PrivacyMode')}</span>
                <span className={styles.counterBadge}>{privacyActiveTargetsCount}/8</span>
                <Icon
                  name="down"
                  className={buildClassName(styles.chevron, isPrivacyExpanded && styles.open)}
                />
              </div>
              <span className={styles.subtitleText}>{getEthernetString(lang, 'PrivacyModeDesc')}</span>
            </div>
          </div>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="privacy-mode-master-switch"
              label={getEthernetString(lang, 'PrivacyMode')}
              checked={privacySettings.enabled}
              onCheck={(checked) => updatePrivacyField('enabled', checked)}
            />
          </div>
        </div>

        <div className={styles.row}>
          <span className={styles.titleText}>{getEthernetString(lang, 'PrivacyEffectStyle')}</span>
          <div className={styles.modePillGroup}>
            {(['blur', 'ransom'] as PrivacyEffectMode[]).map((effectMode) => (
              <button
                key={effectMode}
                type="button"
                className={buildClassName(
                  styles.modePillBtn,
                  privacySettings.mode === effectMode && styles.active,
                )}
                onClick={(e) => {
                  e.stopPropagation();
                  updatePrivacyField('mode', effectMode);
                }}
              >
                {getEthernetString(lang, effectMode === 'blur' ? 'PrivacyStyleBlur' : 'PrivacyStyleRansom')}
              </button>
            ))}
          </div>
        </div>

        <div
          className={styles.row}
          onClick={() => updatePrivacyField('revealOnHover', !privacySettings.revealOnHover)}
        >
          <span className={styles.titleText}>{getEthernetString(lang, 'PrivacyRevealOnHover')}</span>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="privacy-reveal-hover-switch"
              label={getEthernetString(lang, 'PrivacyRevealOnHover')}
              checked={privacySettings.revealOnHover}
              onCheck={(checked) => updatePrivacyField('revealOnHover', checked)}
            />
          </div>
        </div>

        {isPrivacyExpanded && (
          <div className={styles.subOptionsContainer}>
            {([
              { key: 'avatars', labelKey: 'PrivacyTargetAvatars' },
              { key: 'chatNames', labelKey: 'PrivacyTargetNames' },
              { key: 'messagePreviews', labelKey: 'PrivacyTargetPreviews' },
              { key: 'media', labelKey: 'PrivacyTargetMedia' },
              { key: 'phoneNumbers', labelKey: 'PrivacyTargetPhones' },
              { key: 'usernames', labelKey: 'PrivacyTargetUsernames' },
              { key: 'linkedChannels', labelKey: 'PrivacyTargetLinkedChannels' },
              { key: 'bio', labelKey: 'PrivacyTargetBio' },
            ] as { key: keyof PrivacyTargets; labelKey: string }[]).map(({ key, labelKey }) => (
              <div
                key={key}
                className={styles.checkboxRow}
                onClick={() => togglePrivacyTarget(key)}
              >
                <Checkbox
                  checked={privacySettings.targets[key]}
                  label={getEthernetString(lang, labelKey)}
                  onChange={() => {}}
                />
              </div>
            ))}
          </div>
        )}
      </Island>
    </div>
  );
};

export default memo(SettingsEthernetFunctions);
