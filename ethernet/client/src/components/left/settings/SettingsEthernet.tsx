import type { FC } from '../../../lib/teact/teact';
import { memo } from '../../../lib/teact/teact';
import { getActions } from '../../../global';

import { SettingsScreens } from '../../../types';

import { getEthernetString } from '../../../util/ethernetLang';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';

import advancedIconSvg from '../../../assets/ethernet-icons/advanced-icon-colored.svg?raw';
import experimentIconSvg from '../../../assets/ethernet-icons/experiment-icon-colored.svg?raw';
import homeIconSvg from '../../../assets/ethernet-icons/home-icon-colored.svg?raw';
import languageIconSvg from '../../../assets/ethernet-icons/language-icon-colored.svg?raw';
import networkIconSvg from '../../../assets/ethernet-icons/network-icon-colored.svg?raw';
import pluginIconSvg from '../../../assets/ethernet-icons/plugin-icon-colored.svg?raw';
import themeIconSvg from '../../../assets/ethernet-icons/theme-icon-colored.svg?raw';

import Island from '../../gili/layout/Island';
import ListItem from '../../ui/ListItem';
import EthernetAnimatedLogo from './EthernetAnimatedLogo';
import EthernetColoredIcon from './EthernetColoredIcon';

import styles from './SettingsEthernet.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

const SettingsEthernet: FC<OwnProps> = ({ isActive, onReset }) => {
  const { openSettingsScreen, openChatByUsername } = getActions();
  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const openHome = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetFunctions }));
  const openAdvanced = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetAdvanced }));
  const openThemes = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetThemes }));
  const openPlugins = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetPlugins }));
  const openTranslator = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetTranslator }));
  const openNetwork = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.EthernetNetwork }));
  const openExperimental = useLastCallback(() => openSettingsScreen({ screen: SettingsScreens.Experimental }));
  const openEthernetChannel = useLastCallback(() => openChatByUsername({ username: 'ethernetgram' }));

  return (
    <div className="settings-content custom-scroll">
      <div className={styles.logoHeader}>
        <EthernetAnimatedLogo onClick={openEthernetChannel} />
      </div>

      {/* Block 1: Home & Advanced */}
      <Island className={styles.blockIsland}>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={homeIconSvg} color="rgb(224, 148, 72)" />}
          onClick={openHome}
        >
          <span className="title">{getEthernetString(lang, 'EthernetFunctions')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetFunctionsDesc')}</span>
        </ListItem>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={advancedIconSvg} color="rgb(72, 90, 224)" />}
          onClick={openAdvanced}
        >
          <span className="title">{getEthernetString(lang, 'EthernetAdvanced')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetAdvancedDesc')}</span>
        </ListItem>
      </Island>

      {/* Block 2: Themes, Plugins, Translator, Network, Experiment */}
      <Island className={styles.blockIsland}>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={themeIconSvg} color="rgb(79, 189, 71)" />}
          onClick={openThemes}
        >
          <span className="title">{getEthernetString(lang, 'EthernetThemes')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetThemesDesc')}</span>
        </ListItem>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={pluginIconSvg} color="rgb(140, 72, 224)" />}
          onClick={openPlugins}
        >
          <span className="title">{getEthernetString(lang, 'EthernetPlugins')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetPluginsDesc')}</span>
        </ListItem>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={languageIconSvg} color="rgb(53, 128, 218)" />}
          onClick={openTranslator}
        >
          <span className="title">{getEthernetString(lang, 'EthernetTranslator')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetTranslatorDesc')}</span>
        </ListItem>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={networkIconSvg} color="rgb(218, 56, 106)" />}
          onClick={openNetwork}
        >
          <span className="title">{getEthernetString(lang, 'EthernetNetwork')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetNetworkDesc')}</span>
        </ListItem>
        <ListItem
          multiline
          narrow
          leftElement={<EthernetColoredIcon svg={experimentIconSvg} color="rgb(207, 55, 36)" />}
          onClick={openExperimental}
        >
          <span className="title">{getEthernetString(lang, 'EthernetExperimental')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetExperimentalDesc')}</span>
        </ListItem>
      </Island>
    </div>
  );
};

export default memo(SettingsEthernet);
