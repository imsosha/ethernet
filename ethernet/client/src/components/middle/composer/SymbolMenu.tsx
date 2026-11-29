import type { FC } from '@teact';
import {
  memo, useEffect, useLayoutEffect, useRef, useState,
} from '@teact';
import { getActions, withGlobal } from '../../../global';

import type { ApiSticker, ApiVideo } from '../../../api/types';
import type { GlobalActions } from '../../../global';
import type { AnimationLevel, ThreadId } from '../../../types';
import type { MenuPositionOptions } from '../../ui/Menu';

import { requestMutation } from '../../../lib/fasterdom/fasterdom';
import { selectIsContextMenuTranslucent, selectIsRightColumnShown, selectTabState } from '../../../global/selectors';
import { selectSharedSettings } from '../../../global/selectors/sharedState';
import { IS_TOUCH_ENV } from '../../../util/browser/windowEnvironment';
import buildClassName from '../../../util/buildClassName';
import { resolveTransitionName } from '../../../util/resolveTransitionName';

import useAppLayout from '../../../hooks/useAppLayout';
import useLastCallback from '../../../hooks/useLastCallback';
import useOldLang from '../../../hooks/useOldLang';
import { useRightColumnResize } from '../../../hooks/useRightColumnResize';
import useShowTransitionDeprecated from '../../../hooks/useShowTransitionDeprecated';

import Button from '../../ui/Button';
import Menu from '../../ui/Menu';
import Portal from '../../ui/Portal';
import Transition from '../../ui/Transition';
import EmojiPicker from './EmojiPicker';
import GifPicker from './GifPicker';
import StickerPicker from './StickerPicker';
import SymbolMenuFooter, { SYMBOL_MENU_TAB_TITLES, SymbolMenuTabs } from './SymbolMenuFooter';

import './SymbolMenu.scss';

const ANIMATION_DURATION = 350;

export type OwnProps = {
  chatId: string;
  threadId?: ThreadId;
  isOpen: boolean;
  canSendStickers?: boolean;
  canSendGifs?: boolean;
  isMessageComposer?: boolean;
  idPrefix: string;
  onLoad: () => void;
  onClose: () => void;
  onEmojiSelect: (emoji: string) => void;
  onCustomEmojiSelect: (emoji: ApiSticker) => void;
  onStickerSelect?: (
    sticker: ApiSticker,
    isSilent?: boolean,
    shouldSchedule?: boolean,
    shouldPreserveInput?: boolean,
    canUpdateStickerSetsOrder?: boolean,
  ) => void;
  onGifSelect?: (gif: ApiVideo, isSilent?: boolean, shouldSchedule?: boolean) => void;
  onGifAddCaption?: (gif: ApiVideo) => void;
  onRemoveSymbol: () => void;
  addRecentEmoji: GlobalActions['addRecentEmoji'];
  addRecentCustomEmoji: GlobalActions['addRecentCustomEmoji'];
  className?: string;
  isAttachmentModal?: boolean;
  canSendPlainText?: boolean;
  onMouseEnter?: NoneToVoidFunction;
  onMouseLeave?: NoneToVoidFunction;
}
& MenuPositionOptions;

type StateProps = {
  isLeftColumnShown: boolean;
  isRightColumnShown: boolean;
  isBackgroundTranslucent?: boolean;
  animationLevel: AnimationLevel;
};

let isActivated = false;

const SymbolMenu: FC<OwnProps & StateProps> = ({
  chatId,
  threadId,
  isOpen,
  canSendStickers,
  canSendGifs,
  isMessageComposer,
  idPrefix,
  isAttachmentModal,
  canSendPlainText,
  className,
  onLoad,
  onClose,
  onEmojiSelect,
  onCustomEmojiSelect,
  onStickerSelect,
  onGifSelect,
  onGifAddCaption,
  onRemoveSymbol,
  addRecentEmoji,
  addRecentCustomEmoji,
  isLeftColumnShown,
  isRightColumnShown,
  isBackgroundTranslucent,
  animationLevel,
  onMouseEnter,
  onMouseLeave,
  ...menuPositionOptions
}) => {
  const { loadEmojiSearchGroups, loadEmojiStickerGroups, toggleChatInfo } = getActions();

  const [activeTab, setActiveTab] = useState<SymbolMenuTabs>(SymbolMenuTabs.Emoji);
  const [recentEmojis, setRecentEmojis] = useState<string[]>([]);
  const [recentCustomEmojis, setRecentCustomEmojis] = useState<string[]>([]);
  const { isMobile } = useAppLayout();
  const { initResize: initRightResize, resetResize: resetRightResize } = useRightColumnResize();
  const [isEmojiSidebar, setIsEmojiSidebar] = useState(
    () => document.documentElement.getAttribute('data-emoji-sidebar') === 'true',
  );

  useEffect(() => {
    const sync = () => {
      setIsEmojiSidebar(document.documentElement.getAttribute('data-emoji-sidebar') === 'true');
    };
    window.addEventListener('ethernet:mod-changed', sync);
    window.addEventListener('ethernet:theme-changed', sync);
    return () => {
      window.removeEventListener('ethernet:mod-changed', sync);
      window.removeEventListener('ethernet:theme-changed', sync);
    };
  }, []);

  const isSidebarMode = Boolean(isEmojiSidebar && !isMobile && !isAttachmentModal && isMessageComposer);

  const { shouldRender, transitionClassNames } = useShowTransitionDeprecated(
    isOpen,
    isSidebarMode ? undefined : onClose,
    false,
    false,
  );

  const prevIsOpenRef = useRef(isOpen);
  const prevIsRightColumnShownRef = useRef(isRightColumnShown);

  useLayoutEffect(() => {
    const mainEl = document.getElementById('Main');
    if (!mainEl) return undefined;
    if (isSidebarMode && isOpen) {
      mainEl.classList.add('symbol-sidebar-open');
    } else {
      mainEl.classList.remove('symbol-sidebar-open');
    }
    return () => {
      mainEl.classList.remove('symbol-sidebar-open');
    };
  }, [isSidebarMode, isOpen]);

  useEffect(() => {
    const justOpened = isOpen && !prevIsOpenRef.current;
    const rightColumnJustOpened = isRightColumnShown && !prevIsRightColumnShownRef.current;

    if (isSidebarMode) {
      if (justOpened && isRightColumnShown) {
        toggleChatInfo({ force: false });
      } else if (isOpen && rightColumnJustOpened) {
        onClose();
      }
    }

    prevIsOpenRef.current = isOpen;
    prevIsRightColumnShownRef.current = isRightColumnShown;
  }, [isSidebarMode, isOpen, isRightColumnShown, onClose, toggleChatInfo]);

  const lang = useOldLang();

  if (!isActivated && isOpen) {
    isActivated = true;
  }

  useEffect(() => {
    onLoad();
  }, [onLoad]);

  useEffect(() => {
    if (isOpen) {
      loadEmojiSearchGroups();
      loadEmojiStickerGroups();
    }
  }, [isOpen]);

  // If we can't send plain text, we should always show the stickers tab
  useEffect(() => {
    if (canSendPlainText) return;
    setActiveTab(SymbolMenuTabs.Stickers);
  }, [canSendPlainText]);

  useLayoutEffect(() => {
    if (!isMobile || !isOpen || isAttachmentModal) {
      return undefined;
    }

    document.body.classList.add('enable-symbol-menu-transforms');
    document.body.classList.add('is-symbol-menu-open');

    return () => {
      document.body.classList.remove('is-symbol-menu-open');

      setTimeout(() => {
        requestMutation(() => {
          document.body.classList.remove('enable-symbol-menu-transforms');
        });
      }, ANIMATION_DURATION);
    };
  }, [isAttachmentModal, isMobile, isOpen]);

  const recentEmojisRef = useRef(recentEmojis);
  recentEmojisRef.current = recentEmojis;
  useEffect(() => {
    if (!recentEmojisRef.current.length || isOpen) {
      return;
    }

    recentEmojisRef.current.forEach((name) => {
      addRecentEmoji({ emoji: name });
    });

    setRecentEmojis([]);
  }, [isOpen, addRecentEmoji]);

  const handleEmojiSelect = useLastCallback((emoji: string, name: string) => {
    setRecentEmojis((emojis) => [...emojis, name]);

    onEmojiSelect(emoji);
  });

  const recentCustomEmojisRef = useRef(recentCustomEmojis);
  recentCustomEmojisRef.current = recentCustomEmojis;
  useEffect(() => {
    if (!recentCustomEmojisRef.current.length || isOpen) {
      return;
    }

    recentCustomEmojisRef.current.forEach((documentId) => {
      addRecentCustomEmoji({
        documentId,
      });
    });

    setRecentCustomEmojis([]);
  }, [isOpen, addRecentCustomEmoji]);

  const handleCustomEmojiSelect = useLastCallback((emoji: ApiSticker) => {
    setRecentCustomEmojis((ids) => [...ids, emoji.id]);

    onCustomEmojiSelect(emoji);
  });

  const handleStickerSelect = useLastCallback((
    sticker: ApiSticker, isSilent?: boolean, shouldSchedule?: boolean, canUpdateStickerSetsOrder?: boolean,
  ) => {
    onStickerSelect?.(sticker, isSilent, shouldSchedule, true, canUpdateStickerSetsOrder);
  });

  function renderContent(isActive: boolean, isFrom: boolean) {
    switch (activeTab) {
      case SymbolMenuTabs.Emoji:
        return (
          <EmojiPicker
            className="picker-tab"
            isHidden={!isOpen || !isActive}
            idPrefix={idPrefix}
            loadAndPlay={isOpen && (isActive || isFrom)}
            chatId={chatId}
            isTranslucent={!isMobile && isBackgroundTranslucent}
            onEmojiSelect={handleEmojiSelect}
            onCustomEmojiSelect={handleCustomEmojiSelect}
          />
        );
      case SymbolMenuTabs.Stickers:
        return (
          <StickerPicker
            className="picker-tab"
            isHidden={!isOpen || !isActive}
            loadAndPlay={canSendStickers ? isOpen && (isActive || isFrom) : false}
            idPrefix={idPrefix}
            canSendStickers={canSendStickers}
            noContextMenus={!isMessageComposer}
            chatId={chatId}
            threadId={threadId}
            isTranslucent={!isMobile && isBackgroundTranslucent}
            onStickerSelect={handleStickerSelect}
          />
        );
      case SymbolMenuTabs.GIFs:
        return (
          <GifPicker
            className="picker-tab"
            loadAndPlay={canSendGifs ? isOpen && (isActive || isFrom) : false}
            canSendGifs={canSendGifs}
            onGifSelect={onGifSelect}
            onGifAddCaption={onGifAddCaption}
          />
        );
    }

    return undefined;
  }

  function stopPropagation(event: any) {
    event.stopPropagation();
  }

  const content = (
    <>
      <div className="SymbolMenu-main" onClick={stopPropagation}>
        {isActivated && (
          <Transition
            name={resolveTransitionName('slide', animationLevel)}
            activeKey={activeTab}
            renderCount={Object.values(SYMBOL_MENU_TAB_TITLES).length}
          >
            {renderContent}
          </Transition>
        )}
      </div>
      {isMobile && (
        <Button
          round
          faded
          color="translucent"
          ariaLabel={lang('Close')}
          className="symbol-close-button"
          size="tiny"
          onClick={onClose}
          iconName="close"
        />
      )}
      <SymbolMenuFooter
        activeTab={activeTab}
        onSwitchTab={setActiveTab}
        onRemoveSymbol={onRemoveSymbol}
        isAttachmentModal={isAttachmentModal}
        canSendPlainText={canSendPlainText}
        isSidebarMode={isSidebarMode}
        onClose={onClose}
      />
    </>
  );

  if (isSidebarMode) {
    if (!shouldRender) {
      return undefined;
    }

    return (
      <Portal containerSelector="#Main">
        <div
          className={buildClassName('SymbolMenu symbol-sidebar', transitionClassNames, className)}
          onClick={stopPropagation}
        >
          <div
            className="right-column-resize-handle"
            onMouseDown={initRightResize}
            onDoubleClick={resetRightResize}
          />
          {content}
        </div>
      </Portal>
    );
  }

  if (isMobile) {
    if (!shouldRender) {
      return undefined;
    }

    const mobileClassName = buildClassName(
      'SymbolMenu mobile-menu',
      transitionClassNames,
      isLeftColumnShown && 'left-column-open',
      isAttachmentModal && 'in-attachment-modal',
      isMessageComposer && 'in-middle-column',
    );

    if (isAttachmentModal) {
      return (
        <div className={mobileClassName}>
          {content}
        </div>
      );
    }

    return (
      <Portal>
        <div className={mobileClassName}>
          {content}
        </div>
      </Portal>
    );
  }

  const positionOptions: MenuPositionOptions = isAttachmentModal
    ? menuPositionOptions
    : { positionX: 'right', positionY: 'bottom' };

  return (
    <Menu
      isOpen={isOpen}
      onClose={onClose}
      withPortal={isAttachmentModal}
      className={buildClassName('SymbolMenu', className)}
      onCloseAnimationEnd={onClose}
      onMouseEnter={!IS_TOUCH_ENV ? onMouseEnter : undefined}
      onMouseLeave={!IS_TOUCH_ENV ? onMouseLeave : undefined}
      noCloseOnBackdrop={!IS_TOUCH_ENV}
      noCompact
      {...positionOptions}
    >
      {content}
    </Menu>
  );
};

export default memo(withGlobal<OwnProps>(
  (global): Complete<StateProps> => {
    return {
      isLeftColumnShown: selectTabState(global).isLeftColumnShown,
      isRightColumnShown: Boolean(selectIsRightColumnShown(global, false)),
      isBackgroundTranslucent: selectIsContextMenuTranslucent(global),
      animationLevel: selectSharedSettings(global).animationLevel,
    };
  },
)(SymbolMenu));
