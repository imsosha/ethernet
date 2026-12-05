import {
  memo, useCallback,
} from '../../../lib/teact/teact';
import { getActions, withGlobal } from '../../../global';

import type { SharedSettings } from '../../../global/types';
import type { TimeFormat } from '../../../types';
import { SettingsScreens } from '../../../types';
import type { IRadioOption } from '../../ui/RadioGroup';

import { selectSharedSettings } from '../../../global/selectors/sharedState';
import {
  IS_ANDROID, IS_IOS, IS_MAC_OS,
} from '../../../util/browser/windowEnvironment';
import { getEthernetString } from '../../../util/ethernetLang';

import useAppLayout from '../../../hooks/useAppLayout';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';
import useOldLang from '../../../hooks/useOldLang';

import themeIconSvg from '../../../assets/ethernet-icons/theme-icon-colored.svg?raw';

import Island, { IslandTitle } from '../../gili/layout/Island';
import Checkbox from '../../ui/Checkbox';
import ListItem from '../../ui/ListItem';
import RadioGroup from '../../ui/RadioGroup';
import RangeSlider from '../../ui/RangeSlider';
import EthernetColoredIcon from './EthernetColoredIcon';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type StateProps =
  Pick<SharedSettings, (
    'messageTextSize' |
    'messageSendKeyCombo' |
    'shouldReplaceTextShortcuts' |
    'timeFormat'
  )>;

const SettingsGeneral = ({
  isActive,
  messageTextSize,
  messageSendKeyCombo,
  shouldReplaceTextShortcuts,
  timeFormat,
  onReset,
}: OwnProps & StateProps) => {
  const {
    setSharedSettingOption,
    openSettingsScreen,
  } = getActions();

  const lang = useLang();
  const oldLang = useOldLang();

  const { isMobile } = useAppLayout();
  const isMobileDevice = isMobile && (IS_IOS || IS_ANDROID);

  const timeFormatOptions: IRadioOption[] = [{
    label: lang('SettingsTimeFormat12'),
    value: '12h',
  }, {
    label: lang('SettingsTimeFormat24'),
    value: '24h',
  }];

  const keyboardSendOptions = !isMobileDevice ? [
    { value: 'enter', label: lang('SettingsSendEnter'), subLabel: lang('SettingsSendEnterDescription') },
    {
      value: 'ctrl-enter',
      label: lang(IS_MAC_OS || IS_IOS ? 'SettingsSendCmdenter' : 'SettingsSendCtrlenter'),
      subLabel: lang('SettingsSendPlusEnterDescription'),
    },
  ] : undefined;

  const handleMessageTextSizeChange = useCallback((newSize: number) => {
    document.documentElement.style.setProperty(
      '--composer-text-size', `${Math.max(newSize, IS_IOS ? 16 : 15)}px`,
    );
    document.documentElement.style.setProperty('--message-meta-height', `${Math.floor(newSize * 1.25)}px`);
    document.documentElement.style.setProperty('--message-text-size', `${newSize}px`);
    document.documentElement.setAttribute('data-message-text-size', newSize.toString());

    setSharedSettingOption({ messageTextSize: newSize });
  }, []);

  const handleTimeFormatChange = useCallback((newTimeFormat: string) => {
    setSharedSettingOption({ timeFormat: newTimeFormat as TimeFormat });
    setSharedSettingOption({ wasTimeFormatSetManually: true });
  }, []);

  const handleMessageSendComboChange = useCallback((newCombo: string) => {
    setSharedSettingOption({ messageSendKeyCombo: newCombo as SharedSettings['messageSendKeyCombo'] });
  }, []);

  const handleTextShortcutReplacementChange = useLastCallback((shouldReplace: boolean) => {
    setSharedSettingOption({ shouldReplaceTextShortcuts: shouldReplace });
  });

  const handleOpenChatBackground = useLastCallback(() => {
    (window as any).__ethernetWallpapersReturnToThemeEditor = false;
    openSettingsScreen({ screen: SettingsScreens.GeneralChatBackground });
  });

  const handleOpenEthernetThemes = useLastCallback(() => {
    (window as any).__ethernetThemesReturnToGeneral = true;
    openSettingsScreen({ screen: SettingsScreens.EthernetThemes });
  });

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  return (
    <div className="settings-content custom-scroll">
      <Island>
        <ListItem
          leftElement={<EthernetColoredIcon svg={themeIconSvg} color="rgb(79, 189, 71)" />}
          multiline
          narrow
          onClick={handleOpenEthernetThemes}
        >
          <span className="title">{getEthernetString(lang, 'EthernetThemesLinkTitle')}</span>
          <span className="subtitle">{getEthernetString(lang, 'EthernetThemesLinkDesc')}</span>
        </ListItem>
      </Island>

      <IslandTitle dir={lang.isRtl ? 'rtl' : undefined}>{lang('Settings')}</IslandTitle>
      <Island>
        <RangeSlider
          label={lang('TextSize')}
          min={12}
          max={20}
          value={messageTextSize}
          onChange={handleMessageTextSizeChange}
        />
        <ListItem
          icon="photo"
          onClick={handleOpenChatBackground}
        >
          {oldLang('ChatBackground')}
        </ListItem>
      </Island>

      <IslandTitle dir={lang.isRtl ? 'rtl' : undefined}>{lang('SettingsTimeFormat')}</IslandTitle>
      <Island>
        <RadioGroup
          name="timeformat"
          options={timeFormatOptions}
          selected={timeFormat}
          onChange={handleTimeFormatChange}
        />
      </Island>

      <IslandTitle dir={lang.isRtl ? 'rtl' : undefined}>{lang('SettingsKeyboard')}</IslandTitle>
      <Island>
        {keyboardSendOptions && (
          <RadioGroup
            name="keyboard-send-settings"
            options={keyboardSendOptions}
            onChange={handleMessageSendComboChange}
            selected={messageSendKeyCombo}
          />
        )}
        <Checkbox
          label={lang('SettingsAutomaticTextReplacements')}
          subLabel={lang('SettingsAutomaticTextReplacementsInfo')}
          checked={shouldReplaceTextShortcuts}
          onCheck={handleTextShortcutReplacementChange}
        />
      </Island>
    </div>
  );
};

export default memo(withGlobal<OwnProps>(
  (global): Complete<StateProps> => {
    const {
      messageSendKeyCombo,
      shouldReplaceTextShortcuts,
      messageTextSize,
      timeFormat,
    } = selectSharedSettings(global);

    return {
      messageSendKeyCombo,
      shouldReplaceTextShortcuts,
      messageTextSize,
      timeFormat,
    };
  },
)(SettingsGeneral));
