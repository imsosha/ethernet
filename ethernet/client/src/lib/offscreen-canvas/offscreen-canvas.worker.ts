import { createWorkerInterface } from '../../util/createPostMessageInterface';
import fastBlur from '../fastBlur';

const FAST_BLUR_ITERATIONS = 2;

export async function blurThumb(canvas: OffscreenCanvas, thumbData: string, radius: number) {
  const imageBitmap = thumbData.startsWith('data:')
    ? await dataUriToImageBitmap(thumbData)
    : await blobUrlToImageBitmap(thumbData);
  try {
    const { width, height } = canvas;
    const ctx = canvas.getContext('2d')!;
    const isFilterSupported = 'filter' in ctx;

    if (isFilterSupported) {
      ctx.filter = `blur(${radius}px)`;
    }

    ctx.drawImage(imageBitmap, -radius * 2, -radius * 2, width + radius * 4, height + radius * 4);

    if (!isFilterSupported) {
      fastBlur(ctx, 0, 0, width, height, radius, FAST_BLUR_ITERATIONS);
    }
  } finally {
    imageBitmap.close();
  }
}

export async function getAppendixColorFromImage(blobUrl: string, isOwn: boolean) {
  const imageBitmap = await blobUrlToImageBitmap(blobUrl);
  const canvas = new OffscreenCanvas(1, 1);
  try {
    const { width, height } = imageBitmap;
    const ctx = canvas.getContext('2d')!;
    const x = isOwn ? Math.max(0, width - 1) : 0;
    const y = Math.max(0, height - 1);

    ctx.drawImage(imageBitmap, x, y, 1, 1, 0, 0, 1, 1);

    const pixel = Array.from(ctx.getImageData(0, 0, 1, 1).data);
    return `rgba(${pixel.join(',')})`;
  } finally {
    imageBitmap.close();
    canvas.width = 0;
    canvas.height = 0;
  }
}

function dataUriToImageBitmap(dataUri: string) {
  const byteString = atob(dataUri.split(',')[1]);
  const mimeString = dataUri.split(',')[0].split(':')[1].split(';')[0];
  const buffer = new ArrayBuffer(byteString.length);
  const dataArray = new Uint8Array(buffer);

  for (let i = 0; i < byteString.length; i++) {
    dataArray[i] = byteString.charCodeAt(i);
  }

  const blob = new Blob([buffer], { type: mimeString });

  return createImageBitmap(blob);
}

async function blobUrlToImageBitmap(blobUrl: string) {
  const response = await fetch(blobUrl);
  const blob = await response.blob();
  return createImageBitmap(blob);
}

const api = {
  'offscreen-canvas:blurThumb': blurThumb,
  'offscreen-canvas:getAppendixColorFromImage': getAppendixColorFromImage,
};

createWorkerInterface(api, 'media');

export type OffscreenCanvasApi = typeof api;
