import { memo, useEffect, useMemo, useRef, useState } from '../../lib/teact/teact';

import type { ApiPageBlockEmbed } from '../../api/types';

import {
  EMBED_ALLOW_ATTRIBUTES,
  getSafeOrigin,
  IFRAME_SANDBOX_ATTRIBUTES,
  isMessageFromIframe,
  isSafeExternalIframeUrl,
} from '../../util/browser/iframe';
import buildStyle from '../../util/buildStyle';
import { extractInstantViewEmbedUrl } from '../../util/instantViewEmbed';
import { isLiteralObject } from '../../util/iteratees';

import styles from './RichContent.module.scss';

const MIN_EMBED_FRAME_HEIGHT = 16;
const MAX_EMBED_FRAME_HEIGHT = 4000;

type OwnProps = {
  block: ApiPageBlockEmbed;
  title: string;
};

type EmbedFrameResizeEvent = {
  eventType: 'resize_frame';
  eventData: {
    height: number;
  };
};

type EmbedFrameEvent = EmbedFrameResizeEvent;

const EmbedFrame = ({ block, title }: OwnProps) => {
  const frameRef = useRef<HTMLIFrameElement>();
  const [frameHeight, setFrameHeight] = useState<number>();

  const embedUrl = useMemo(() => {
    const raw = block.url || (block.html ? extractInstantViewEmbedUrl(block.html) : undefined);
    return isSafeExternalIframeUrl(raw) ? raw : undefined;
  }, [block.html, block.url]);
  const expectedOrigin = useMemo(() => getSafeOrigin(embedUrl), [embedUrl]);

  useEffect(() => {
    function handleMessage(event: MessageEvent<string>) {
      if (!expectedOrigin || !isMessageFromIframe(event, frameRef.current, expectedOrigin)) {
        return;
      }

      try {
        const parsed: unknown = JSON.parse(event.data);
        const data = parseEmbedFrameEvent(parsed);
        if (!data) {
          return;
        }

        switch (data.eventType) {
          case 'resize_frame': {
            const clampedHeight = Math.min(
              MAX_EMBED_FRAME_HEIGHT,
              Math.max(MIN_EMBED_FRAME_HEIGHT, Math.round(data.eventData.height)),
            );
            setFrameHeight(clampedHeight);
            break;
          }
          default:
            break;
        }
      } catch {
        // Ignore other messages
      }
    }

    window.addEventListener('message', handleMessage);
    return () => window.removeEventListener('message', handleMessage);
  }, [expectedOrigin]);

  if (!embedUrl) {
    return undefined;
  }

  const rawHeight = frameHeight ?? block.height;
  const height = rawHeight !== undefined && Number.isFinite(rawHeight)
    ? Math.min(MAX_EMBED_FRAME_HEIGHT, Math.max(MIN_EMBED_FRAME_HEIGHT, Math.round(rawHeight)))
    : undefined;
  const style = buildStyle(
    block.width !== undefined && `width: ${block.width}px`,
    height !== undefined && `height: ${height}px`,
  );

  return (
    <iframe
      ref={frameRef}
      className={styles.embedFrame}
      src={embedUrl}
      title={title}
      sandbox={IFRAME_SANDBOX_ATTRIBUTES}
      allow={EMBED_ALLOW_ATTRIBUTES}
      referrerPolicy="no-referrer"
      allowFullScreen
      scrolling={block.shouldAllowScrolling ? 'yes' : 'no'}
      style={style}
    />
  );
};

export default memo(EmbedFrame);

function parseEmbedFrameEvent(data: unknown): EmbedFrameEvent | undefined {
  if (!isLiteralObject(data)) {
    return undefined;
  }

  switch (data.eventType) {
    case 'resize_frame': {
      const height = data.eventData?.height;
      if (typeof height !== 'number' || !Number.isFinite(height) || height <= 0) {
        return undefined;
      }

      return {
        eventType: 'resize_frame',
        eventData: { height },
      };
    }
    default:
      return undefined;
  }
}
