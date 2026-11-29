import { oggToWav } from '../oggToWav';

const WHISPER_SAMPLE_RATE = 16000;

export async function decodeMediaToMono16k(arrayBuffer: ArrayBuffer, isVoice: boolean): Promise<Float32Array> {
  const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  if (!AudioCtx) {
    throw new Error('Web Audio API is unavailable');
  }

  const audioCtx = new AudioCtx();
  try {
    let decoded: AudioBuffer;
    try {
      // Pass a detached copy because decodeAudioData detaches its input buffer
      decoded = await audioCtx.decodeAudioData(arrayBuffer.slice(0));
    } catch (err) {
      if (!isVoice) {
        throw err;
      }
      const wavBlob = await oggToWav(new Blob([arrayBuffer], { type: 'audio/ogg' }));
      const wavBuf = await wavBlob.arrayBuffer();
      decoded = await audioCtx.decodeAudioData(wavBuf);
    }

    const targetLength = Math.max(1, Math.ceil(decoded.duration * WHISPER_SAMPLE_RATE));
    const offlineCtx = new OfflineAudioContext(1, targetLength, WHISPER_SAMPLE_RATE);
    const source = offlineCtx.createBufferSource();
    source.buffer = decoded;
    source.connect(offlineCtx.destination);
    source.start(0);

    const rendered = await offlineCtx.startRendering();
    return new Float32Array(rendered.getChannelData(0));
  } finally {
    try {
      await audioCtx.close();
    } catch {}
  }
}
