/* eslint-disable no-console */
import {
  AutoModelForSpeechSeq2Seq,
  AutoProcessor,
  AutoTokenizer,
  AutomaticSpeechRecognitionPipeline,
  Tensor,
  env,
} from '@huggingface/transformers';

interface TranscribeRequest {
  id: number;
  type: 'transcribe';
  model: string;
  language: string;
  pcm: Float32Array;
}

interface DisposeRequest {
  id: number;
  type: 'dispose';
}

type WorkerRequest = TranscribeRequest | DisposeRequest;

let isConfigured = false;
let loadedModelId = '';
let asrPipeline: any;
let loadedModel: any;
let loadedProcessor: any;
let pipelinePromise: Promise<any> | undefined;

function configureTransformersEnv() {
  if (isConfigured) return;
  isConfigured = true;
  const origin = self.location.origin;

  env.allowRemoteModels = false;
  env.allowLocalModels = true;
  env.localModelPath = '/ethernet/transcriptions/';
  env.useBrowserCache = false;
  (env as { useWasmCache?: boolean }).useWasmCache = false;

  const onnxBackend = (env as { backends?: { onnx?: any } }).backends?.onnx;
  if (onnxBackend?.wasm) {
    onnxBackend.wasm.numThreads = 1;
    onnxBackend.wasm.proxy = false;
    onnxBackend.wasm.wasmPaths = {
      mjs: `${origin}/ort/ort-wasm-simd-threaded.mjs`,
      wasm: `${origin}/ort/ort-wasm-simd-threaded.wasm`,
    };
  }
}

async function disposePipeline() {
  const active = asrPipeline;
  const model = loadedModel;
  asrPipeline = undefined;
  loadedModel = undefined;
  loadedProcessor = undefined;
  pipelinePromise = undefined;
  loadedModelId = '';
  try { await active?.dispose?.(); } catch {}
  try { await model?.dispose?.(); } catch {}
}

async function ensurePipeline(modelId: string): Promise<any> {
  configureTransformersEnv();

  if (asrPipeline && loadedModelId === modelId) {
    return asrPipeline;
  }
  if (pipelinePromise && loadedModelId === modelId) {
    return pipelinePromise;
  }

  await disposePipeline();
  loadedModelId = modelId;
  pipelinePromise = (async () => {
    const opts = {
      dtype: 'q8' as const,
      device: 'wasm' as const,
      local_files_only: true,
    };
    const [tokenizer, processor, model] = await Promise.all([
      AutoTokenizer.from_pretrained(modelId, opts),
      AutoProcessor.from_pretrained(modelId, opts),
      AutoModelForSpeechSeq2Seq.from_pretrained(modelId, opts),
    ]);
    const instance = new AutomaticSpeechRecognitionPipeline({
      task: 'automatic-speech-recognition',
      model,
      tokenizer,
      processor,
    });
    loadedModel = model;
    loadedProcessor = processor;
    asrPipeline = instance;
    return instance;
  })().catch((err) => {
    asrPipeline = undefined;
    loadedModel = undefined;
    loadedProcessor = undefined;
    pipelinePromise = undefined;
    loadedModelId = '';
    throw err;
  });

  return pipelinePromise;
}

async function detectSpeechLanguage(pcm: Float32Array, model: any, processor: any): Promise<string> {
  try {
    const langToId: Record<string, number> | undefined = model?.generation_config?.lang_to_id;
    if (!langToId || !processor?.feature_extractor) {
      return 'ru';
    }
    const sampleSlice = pcm.subarray(0, 16000 * 30);
    const { input_features } = await processor.feature_extractor(sampleSlice);
    const startToken = BigInt(model.generation_config?.decoder_start_token_id ?? 50258);
    const decoder_input_ids = new Tensor('int64', BigInt64Array.from([startToken]), [1, 1]);
    const out = await model({ input_features, decoder_input_ids });
    const logits = out?.logits?.data as ArrayLike<number> | undefined;
    if (!logits) return 'ru';

    let bestLang = 'ru';
    let bestScore = -Infinity;
    for (const [token, tokenId] of Object.entries(langToId)) {
      const idx = Number(tokenId);
      const score = logits[idx];
      if (typeof score === 'number' && score > bestScore) {
        bestScore = score;
        bestLang = token.replace(/^<\||\|>$/g, '');
      }
    }
    return bestLang || 'ru';
  } catch {
    return 'ru';
  }
}

self.addEventListener('message', async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    if (req.type === 'dispose') {
      await disposePipeline();
      self.postMessage({ id: req.id, ok: true });
      return;
    }

    if (req.type === 'transcribe') {
      const transcriber = await ensurePipeline(req.model);
      const language = (!req.language || req.language === 'auto')
        ? await detectSpeechLanguage(req.pcm, loadedModel, loadedProcessor)
        : req.language;

      const output = await transcriber(req.pcm, {
        chunk_length_s: 30,
        stride_length_s: 5,
        task: 'transcribe',
        language,
        return_timestamps: false,
      });
      const text = typeof output?.text === 'string'
        ? output.text.trim()
        : Array.isArray(output)
          ? output.map((chunk: any) => chunk?.text || '').join(' ').trim()
          : '';
      self.postMessage({ id: req.id, ok: true, text });
    }
  } catch (err: any) {
    self.postMessage({
      id: req.id,
      ok: false,
      error: err?.message || String(err),
    });
  }
});
