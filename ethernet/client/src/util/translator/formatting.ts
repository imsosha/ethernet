import type { ApiFormattedText, ApiMessageEntity } from '../../api/types';
import { ApiMessageEntityTypes } from '../../api/types';

const IMMUTABLE_ENTITY_TYPES = new Set<string>([
  ApiMessageEntityTypes.Pre,
  ApiMessageEntityTypes.Code,
  ApiMessageEntityTypes.Url,
  ApiMessageEntityTypes.Mention,
  ApiMessageEntityTypes.Hashtag,
  ApiMessageEntityTypes.Cashtag,
  ApiMessageEntityTypes.BotCommand,
  ApiMessageEntityTypes.Email,
  ApiMessageEntityTypes.Phone,
  ApiMessageEntityTypes.CustomEmoji,
]);

// Comprehensive emoji matching: regional flags, keycaps, subdivision tag flags, ZWJ pictographics, and dingbats
const EMOJI_SEQUENCE_REGEX = /(?:[\u{1F1E6}-\u{1F1FF}]{2}|[0-9#*]\uFE0F?\u20E3|\u{1F3F4}[\u{E0061}-\u{E007A}]+?\u{E007F}|(?:\p{Extended_Pictographic}|\p{Emoji_Presentation})(?:\uFE0F|\p{Emoji_Modifier})?(?:\u200D(?:\p{Extended_Pictographic}|\p{Emoji_Presentation})(?:\uFE0F|\p{Emoji_Modifier})?)*|[\u203C\u2049\u2122\u2139\u2194-\u21AA\u231A-\u23FA\u24C2\u25AA-\u27BF\u2934-\u2B55\u3030\u303D\u3297\u3299]\uFE0F?)/gu;

export type PlaceholderMode = 'html' | 'text';

const HTML_MARKER_REGEX = /<x\s+id=["']?(\d+)["']?\s*(?:\/>|>\s*<\/x>)/gi;
const TEXT_MARKER_REGEX = /\[?\s*ETH\s*(\d+)\s*\]?/gi;

export interface ProtectedSpan {
  index: number;
  rawText: string;
  entity?: ApiMessageEntity;
  hadTrailingSpace?: boolean;
}

export interface ParagraphBoundaryPiece {
  spanIndex?: number;
  text: string;
}

export interface ParagraphMeta {
  leading: ParagraphBoundaryPiece[];
  trailing: ParagraphBoundaryPiece[];
}

export interface ProtectedExtraction {
  mode: PlaceholderMode;
  paragraphs: string[];
  paragraphMeta: ParagraphMeta[];
  separators: string[];
  spans: ProtectedSpan[];
  hasTranslatableContent: boolean;
}

function escapeHtmlText(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

function unescapeHtmlText(raw: string): string {
  return raw
    .replace(/&#39;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');
}

function makeMarker(index: number, mode: PlaceholderMode): string {
  return mode === 'html' ? `<x id="${index}"></x>` : `[ETH${index}]`;
}

type TokenChunk = { spanIndex?: number; raw: string; translatable?: string };

function trimBoundaryTokens(chunks: TokenChunk[]): {
  leading: ParagraphBoundaryPiece[];
  coreChunks: TokenChunk[];
  trailing: ParagraphBoundaryPiece[];
} {
  let start = 0;
  const leading: ParagraphBoundaryPiece[] = [];
  while (start < chunks.length) {
    const ch = chunks[start];
    if (ch.spanIndex !== undefined || !ch.raw.trim()) {
      leading.push({ spanIndex: ch.spanIndex, text: ch.raw });
      start++;
    } else {
      break;
    }
  }

  let end = chunks.length;
  const trailingReversed: ParagraphBoundaryPiece[] = [];
  while (end > start) {
    const ch = chunks[end - 1];
    if (ch.spanIndex !== undefined || !ch.raw.trim()) {
      trailingReversed.push({ spanIndex: ch.spanIndex, text: ch.raw });
      end--;
    } else {
      break;
    }
  }

  return {
    leading,
    coreChunks: chunks.slice(start, end),
    trailing: trailingReversed.reverse(),
  };
}

export function extractProtectedText(
  formatted: ApiFormattedText,
  mode: PlaceholderMode = 'html',
): ProtectedExtraction {
  const text = formatted.text || '';
  const entities = formatted.entities || [];

  const intervals: { start: number; end: number; entity?: ApiMessageEntity }[] = [];

  for (const entity of entities) {
    if (
      IMMUTABLE_ENTITY_TYPES.has(entity.type)
      && entity.length > 0
      && entity.offset >= 0
      && entity.offset + entity.length <= text.length
    ) {
      intervals.push({
        start: entity.offset,
        end: entity.offset + entity.length,
        entity,
      });
    }
  }

  for (const match of text.matchAll(EMOJI_SEQUENCE_REGEX)) {
    const start = match.index ?? -1;
    if (start < 0) continue;
    const end = start + match[0].length;
    const overlapsEntity = intervals.some((item) => !(end <= item.start || start >= item.end));
    if (!overlapsEntity) {
      intervals.push({ start, end });
    }
  }

  intervals.sort((a, b) => (a.start - b.start) || ((b.end - b.start) - (a.end - a.start)));

  // Filter out nested intervals inside an outer protected span
  const merged: typeof intervals = [];
  for (const item of intervals) {
    const prev = merged[merged.length - 1];
    if (prev && item.start < prev.end) {
      continue;
    }
    merged.push(item);
  }

  const spans: ProtectedSpan[] = [];
  const pieces: { start: number; end: number; spanIndex?: number; raw: string }[] = [];
  let cursor = 0;

  for (const item of merged) {
    if (item.start > cursor) {
      pieces.push({ start: cursor, end: item.start, raw: text.slice(cursor, item.start) });
    }
    const index = spans.length;
    const rawText = text.slice(item.start, item.end);
    const nextChar = text[item.end];
    spans.push({
      index,
      rawText,
      entity: item.entity,
      hadTrailingSpace: Boolean(nextChar && /\s/.test(nextChar)),
    });
    pieces.push({ start: item.start, end: item.end, spanIndex: index, raw: rawText });
    cursor = item.end;
  }

  if (cursor < text.length) {
    pieces.push({ start: cursor, end: text.length, raw: text.slice(cursor) });
  }

  // Split into newline-separated paragraphs while keeping atomic spans intact
  const rawParagraphChunks: TokenChunk[][] = [[]];
  const separators: string[] = [];

  for (const piece of pieces) {
    if (piece.spanIndex !== undefined) {
      rawParagraphChunks[rawParagraphChunks.length - 1].push({
        spanIndex: piece.spanIndex,
        raw: piece.raw,
        translatable: makeMarker(piece.spanIndex, mode),
      });
      continue;
    }

    const nlRegex = /\n+/g;
    let last = 0;
    for (const m of piece.raw.matchAll(nlRegex)) {
      const idx = m.index ?? 0;
      if (idx > last) {
        const sub = piece.raw.slice(last, idx);
        rawParagraphChunks[rawParagraphChunks.length - 1].push({
          raw: sub,
          translatable: mode === 'html' ? escapeHtmlText(sub) : sub,
        });
      }
      separators.push(m[0]);
      rawParagraphChunks.push([]);
      last = idx + m[0].length;
    }
    if (last < piece.raw.length) {
      const sub = piece.raw.slice(last);
      rawParagraphChunks[rawParagraphChunks.length - 1].push({
        raw: sub,
        translatable: mode === 'html' ? escapeHtmlText(sub) : sub,
      });
    }
  }

  const paragraphs: string[] = [];
  const paragraphMeta: ParagraphMeta[] = [];
  let hasTranslatableContent = false;

  for (const chunks of rawParagraphChunks) {
    const { leading, coreChunks, trailing } = trimBoundaryTokens(chunks);
    const core = coreChunks.map((c) => c.translatable ?? c.raw).join('');
    paragraphs.push(core);
    paragraphMeta.push({ leading, trailing });
    if (coreChunks.some((c) => c.spanIndex === undefined && c.raw.trim().length > 0)) {
      hasTranslatableContent = true;
    }
  }

  return {
    mode,
    paragraphs,
    paragraphMeta,
    separators,
    spans,
    hasTranslatableContent,
  };
}

export function restoreProtectedText(
  translatedParagraphs: string[],
  extraction: ProtectedExtraction,
): ApiFormattedText {
  const {
    mode,
    paragraphs,
    paragraphMeta,
    separators,
    spans,
  } = extraction;

  const markerRegex = mode === 'html' ? HTML_MARKER_REGEX : TEXT_MARKER_REGEX;
  const restoredEntities: ApiMessageEntity[] = [];
  const usedIndices = new Set<number>();
  let output = '';

  const appendSpanPiece = (spanIndex: number) => {
    const span = spans[spanIndex];
    if (!span) return;
    const entityOffset = output.length;
    output += span.rawText;
    if (span.entity && !usedIndices.has(spanIndex)) {
      restoredEntities.push({
        ...span.entity,
        offset: entityOffset,
        length: span.rawText.length,
      });
    }
    usedIndices.add(spanIndex);
  };

  for (let i = 0; i < paragraphs.length; i++) {
    const meta = paragraphMeta[i] || { leading: [], trailing: [] };
    for (const piece of meta.leading) {
      if (piece.spanIndex !== undefined) {
        appendSpanPiece(piece.spanIndex);
      } else {
        output += piece.text;
      }
    }

    const coreExpected = paragraphs[i];
    const translatedCore = coreExpected ? (translatedParagraphs[i] ?? coreExpected) : '';

    if (translatedCore) {
      let lastIndex = 0;
      const re = new RegExp(markerRegex.source, markerRegex.flags);
      for (const match of translatedCore.matchAll(re)) {
        const fullMatch = match[0];
        const idxNum = Number(match[1]);
        const span = spans[idxNum];
        if (!span || Number.isNaN(idxNum)) {
          continue;
        }
        const matchStart = match.index ?? 0;
        if (matchStart > lastIndex) {
          const segment = translatedCore.slice(lastIndex, matchStart);
          const unescaped = mode === 'html' ? unescapeHtmlText(segment) : segment;
          output += unescaped.replace(/ {2,}$/, ' ');
        }

        appendSpanPiece(idxNum);
        lastIndex = matchStart + fullMatch.length;
        const nextSlice = translatedCore.slice(lastIndex);
        if (span.hadTrailingSpace && !span.entity && nextSlice && /^[\p{L}\p{N}]/u.test(nextSlice)) {
          output += ' ';
        }
      }

      if (lastIndex < translatedCore.length) {
        const tailSeg = translatedCore.slice(lastIndex);
        const unescapedTail = mode === 'html' ? unescapeHtmlText(tailSeg) : tailSeg;
        output += lastIndex > 0 ? unescapedTail.replace(/^ {2,}/, ' ') : unescapedTail;
      }
    }

    for (const piece of meta.trailing) {
      if (piece.spanIndex !== undefined) {
        appendSpanPiece(piece.spanIndex);
      } else {
        output += piece.text;
      }
    }

    if (i < separators.length) {
      output += separators[i];
    }
  }

  // Append any remaining spans (both entities and Unicode emojis) if an NMT model dropped an inline marker
  for (const span of spans) {
    if (!usedIndices.has(span.index)) {
      if (output.length > 0 && !output.endsWith(' ') && !output.endsWith('\n')) {
        output += ' ';
      }
      appendSpanPiece(span.index);
    }
  }

  return restoredEntities.length
    ? { text: output, entities: restoredEntities }
    : { text: output };
}
