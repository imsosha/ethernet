import type { FC } from '../../../lib/teact/teact';
import {
  memo,
  useCallback,
  useEffect,
  useState,
} from '../../../lib/teact/teact';

import { getEthernetString } from '../../../util/ethernetLang';
import {
  type GhostSettings,
  type GhostStorage,
  getGhostStorage,
  saveGhostStorage,
  subscribeGhostStorage,
} from '../../../util/ghostMode';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';

import Island from '../../gili/layout/Island';
import Switcher from '../../ui/Switcher';

import styles from './SettingsEthernetFunctions.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

const SettingsEthernetAdvanced: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const [ghostStorage, setGhostStorageState] = useState<GhostStorage>(() => getGhostStorage());

  useEffect(() => {
    return subscribeGhostStorage((storage) => {
      setGhostStorageState({ ...storage });
    });
  }, []);

  const updateGlobalSetting = useCallback((key: keyof GhostSettings, value: boolean) => {
    saveGhostStorage({
      ...ghostStorage,
      global: {
        ...ghostStorage.global,
        [key]: value,
      },
    });
  }, [ghostStorage]);

  const disableCloseToTray = Boolean(ghostStorage.global?.disableCloseToTray);
  const disableNftGifts = Boolean(ghostStorage.global?.disableNftGifts);

  return (
    <div className="settings-content custom-scroll">
      <Island className={styles.sectionIsland}>
        <div
          className={styles.row}
          onClick={() => updateGlobalSetting('disableCloseToTray', !disableCloseToTray)}
        >
          <div className={styles.titleWithSubtitle}>
            <span className={styles.titleText}>{getEthernetString(lang, 'EthernetDisableCloseToTray')}</span>
            <span className={styles.subtitleText}>{getEthernetString(lang, 'EthernetDisableCloseToTrayDesc')}</span>
          </div>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="advanced-disable-close-to-tray-switch"
              label={getEthernetString(lang, 'EthernetDisableCloseToTray')}
              checked={disableCloseToTray}
              onCheck={(checked) => updateGlobalSetting('disableCloseToTray', checked)}
            />
          </div>
        </div>

        <div
          className={styles.row}
          onClick={() => updateGlobalSetting('disableNftGifts', !disableNftGifts)}
        >
          <div className={styles.titleWithSubtitle}>
            <span className={styles.titleText}>{getEthernetString(lang, 'EthernetDisableNftGifts')}</span>
            <span className={styles.subtitleText}>{getEthernetString(lang, 'EthernetDisableNftGiftsDesc')}</span>
          </div>
          <div className={styles.switcherWrapper} onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="advanced-disable-nft-gifts-switch"
              label={getEthernetString(lang, 'EthernetDisableNftGifts')}
              checked={disableNftGifts}
              onCheck={(checked) => updateGlobalSetting('disableNftGifts', checked)}
            />
          </div>
        </div>
      </Island>
    </div>
  );
};

export default memo(SettingsEthernetAdvanced);
