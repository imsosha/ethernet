/* eslint-disable no-console */
import loadBergamot from '../../lib/bergamot/bergamot-translator';

interface ModelManifestFile {
  fileType: 'model' | 'lex' | 'vocab' | 'srcvocab' | 'trgvocab';
  name: string;
  size: number;
  hash?: string;
}

interface ModelManifest {
  pair: string;
  fromLang: string;
  toLang: string;
  version: string;
  files: ModelManifestFile[];
}

interface TranslateRequest {
  id: number;
  type: 'translate';
  fromLang: string;
  toLang: string;
  pairs: string[];
  texts: string[];
  html?: boolean;
}

interface DisposeRequest {
  id: number;
  type: 'dispose';
}

type WorkerRequest = TranslateRequest | DisposeRequest;

const ALIGNMENTS: Record<string, number> = {
  model: 256,
  lex: 64,
  vocab: 64,
  srcvocab: 64,
  trgvocab: 64,
};

let bergamotPromise: Promise<any> | undefined;
let bergamotInstance: any;
let translationService: any;
let loadedPairsKey = '';
let loadedModels: any[] = [];
let loadedMemories: any[] = [];
let loadedVocabLists: any[] = [];

function resolveOriginUrl(path: string): string {
  return new URL(path, self.location.origin).href;
}

async function fetchWasmBinary(): Promise<ArrayBuffer> {
  const gzUrl = resolveOriginUrl('/translations/bergamot-translator.wasm.gz');
  const response = await fetch(gzUrl);
  if (!response.ok) {
    throw new Error(`Failed to fetch bergamot-translator.wasm.gz: ${response.status}`);
  }
  const compressed = new Uint8Array(await response.arrayBuffer());
  // Gzip header starts with 0x1f 0x8b
  if (compressed.length >= 2 && compressed[0] === 0x1f && compressed[1] === 0x8b) {
    const stream = new Blob([compressed]).stream().pipeThrough(new DecompressionStream('gzip'));
    return new Response(stream).arrayBuffer();
  }
  return compressed.buffer;
}

async function ensureBergamot(): Promise<any> {
  if (bergamotInstance && translationService) {
    return bergamotInstance;
  }
  if (!bergamotPromise) {
    bergamotPromise = (async () => {
      const wasmBinary = await fetchWasmBinary();
      const instance = await new Promise<any>((resolve, reject) => {
        const mod = loadBergamot({
          INITIAL_MEMORY: 41_943_040,
          wasmBinary,
          print: () => {},
          printErr: (msg: string) => console.warn('[bergamot-wasm]', msg),
          onAbort: (reason: any) => {
            reject(new Error(`Bergamot WASM aborted: ${String(reason)}`));
          },
          onRuntimeInitialized: async () => {
            await Promise.resolve();
            resolve(mod);
          },
        });
      });
      translationService = new instance.BlockingService({ cacheSize: 128 });
      bergamotInstance = instance;
      return instance;
    })().catch((err) => {
      bergamotPromise = undefined;
      bergamotInstance = undefined;
      translationService = undefined;
      throw err;
    });
  }
  return bergamotPromise;
}

function generateMarianConfig(modelFileName: string): string {
  const gemmPrecision = modelFileName.endsWith('intgemm8.bin')
    ? 'int8shiftAll'
    : 'int8shiftAlphaAll';
  const entries: [string, string][] = [
    ['beam-size', '1'],
    ['normalize', '1.0'],
    ['word-penalty', '0'],
    ['max-length-break', '128'],
    ['mini-batch-words', '1024'],
    ['workspace', '128'],
    ['max-length-factor', '2.0'],
    ['skip-cost', 'true'],
    ['cpu-threads', '0'],
    ['quiet', 'true'],
    ['quiet-translation', 'true'],
    ['gemm-precision', gemmPrecision],
    ['alignment', 'soft'],
  ];
  const indent = '            ';
  return `\n${entries.map(([k, v]) => `${indent}${k}: ${v}`).join('\n')}\n${indent}`;
}

function disposeLoadedModels() {
  for (const model of loadedModels) {
    try { model.delete(); } catch {}
  }
  loadedModels = [];

  for (const vocabList of loadedVocabLists) {
    try { vocabList.delete(); } catch {}
  }
  loadedVocabLists = [];

  for (const mem of loadedMemories) {
    try { mem.delete(); } catch {}
  }
  loadedMemories = [];
  loadedPairsKey = '';
}

async function loadSingleModel(bergamot: any, pair: string): Promise<any> {
  const manifestRes = await fetch(resolveOriginUrl(`/ethernet/translations/${pair}/manifest.json`));
  if (!manifestRes.ok) {
    throw new Error(`Missing installed manifest for pair ${pair}`);
  }
  const manifest = (await manifestRes.json()) as ModelManifest;

  const buffers = await Promise.all(
    manifest.files.map(async (f) => {
      const fileRes = await fetch(resolveOriginUrl(`/ethernet/translations/${pair}/${f.name}`));
      if (!fileRes.ok) {
        throw new Error(`Missing model file ${pair}/${f.name}`);
      }
      return {
        meta: f,
        bytes: new Uint8Array(await fileRes.arrayBuffer()),
      };
    }),
  );

  const alignedByType: Record<string, any> = {};
  let modelFileName = '';

  for (const item of buffers) {
    const { fileType, name } = item.meta;
    const alignment = ALIGNMENTS[fileType] || 64;
    const aligned = new bergamot.AlignedMemory(item.bytes.byteLength, alignment);
    aligned.getByteArrayView().set(item.bytes);
    loadedMemories.push(aligned);
    alignedByType[fileType] = aligned;
    if (fileType === 'model') {
      modelFileName = name;
    }
  }

  const vocabList = new bergamot.AlignedMemoryList();
  loadedVocabLists.push(vocabList);

  if (alignedByType.vocab) {
    vocabList.push_back(alignedByType.vocab);
  } else if (alignedByType.srcvocab && alignedByType.trgvocab) {
    vocabList.push_back(alignedByType.srcvocab);
    vocabList.push_back(alignedByType.trgvocab);
  } else {
    throw new Error(`Invalid vocabulary layout for pair ${pair}`);
  }

  const config = generateMarianConfig(modelFileName);
  return new bergamot.TranslationModel(
    manifest.fromLang,
    manifest.toLang,
    config,
    alignedByType.model,
    alignedByType.lex ?? null,
    vocabList,
    null,
  );
}

async function ensureModelsLoaded(bergamot: any, pairs: string[]) {
  const nextKey = pairs.join('>');
  if (loadedPairsKey === nextKey && loadedModels.length === pairs.length) {
    return;
  }

  disposeLoadedModels();
  for (const pair of pairs) {
    const model = await loadSingleModel(bergamot, pair);
    loadedModels.push(model);
  }
  loadedPairsKey = nextKey;
}

function runBatchTranslate(bergamot: any, pairs: string[], texts: string[], html = false): string[] {
  if (!texts.length) return [];

  const results = new Array<string>(texts.length).fill('');
  const nonEmptyIndices: number[] = [];
  const messages = new bergamot.VectorString();
  const options = new bergamot.VectorResponseOptions();
  let responses: any;

  try {
    for (let i = 0; i < texts.length; i++) {
      const value = texts[i];
      if (!value || !value.trim()) {
        results[i] = value || '';
        continue;
      }
      nonEmptyIndices.push(i);
      messages.push_back(value);
      options.push_back({
        qualityScores: false,
        alignment: true,
        html,
      });
    }

    if (nonEmptyIndices.length === 0) {
      return results;
    }

    if (loadedModels.length === 1) {
      responses = translationService.translate(loadedModels[0], messages, options);
    } else if (loadedModels.length === 2) {
      responses = translationService.translateViaPivoting(
        loadedModels[0],
        loadedModels[1],
        messages,
        options,
      );
    } else {
      throw new Error(`Unsupported model chain length for ${pairs.join(' -> ')}`);
    }

    for (let j = 0; j < nonEmptyIndices.length; j++) {
      const resp = responses.get(j);
      results[nonEmptyIndices[j]] = resp.getTranslatedText();
      try { resp.delete?.(); } catch {}
    }

    return results;
  } finally {
    try { responses?.delete?.(); } catch {}
    try { options.delete?.(); } catch {}
    try { messages.delete?.(); } catch {}
  }
}

self.addEventListener('message', async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    if (req.type === 'dispose') {
      disposeLoadedModels();
      try { translationService?.delete?.(); } catch {}
      translationService = undefined;
      bergamotInstance = undefined;
      bergamotPromise = undefined;
      self.postMessage({ id: req.id, ok: true });
      return;
    }

    if (req.type === 'translate') {
      const bergamot = await ensureBergamot();
      await ensureModelsLoaded(bergamot, req.pairs);
      const translations = runBatchTranslate(bergamot, req.pairs, req.texts, Boolean(req.html));
      self.postMessage({ id: req.id, ok: true, translations });
    }
  } catch (err: any) {
    self.postMessage({
      id: req.id,
      ok: false,
      error: err?.message || String(err),
    });
  }
});
