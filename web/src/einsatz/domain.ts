// The domain module in the browser: the very functions the service decides
// with, compiled to WebAssembly. It is fetched after the first screen, once.
//
// The module's interface: a request is written into a buffer from `fl_alloc`,
// `fl_call` and `fl_measure` answer with a pointer and a length packed into one
// 64-bit number, and both buffers are given back with `fl_free`.

type Exports = {
  memory: WebAssembly.Memory;
  fl_alloc(len: number): number;
  fl_free(ptr: number, len: number): void;
  fl_call(ptr: number, len: number): bigint;
  /** Absent in a module built before the measure existed. */
  fl_measure?(ptr: number, len: number, width: number, height: number): bigint;
};

export const MODULE_URL = "/fieldlink.wasm";

/** One unmet item of a visit, as the domain function states it. */
export type UnmetItem = {
  code: string;
  step: string | null;
  capture: string;
  register: string | null;
  check: string | null;
  expected: string | null;
  actual: string | null;
  sentence: string;
};
/** The answer to „Ist es fertig?". */
export type Completeness = { catalog: string; job: string; complete: boolean; items: UnmetItem[]; marks: { code: string; step: string; capture: string; reason: string; sentence: string }[] };
export type SourceFile = { path: string; text: string };
export type Measure = { sharpness: number; brightness: number };

/** The module could not be fetched or would not answer. */
export class DomainError extends Error {}

let loading: Promise<Exports> | null = null;

async function instantiate(): Promise<Exports> {
  const response = await fetch(MODULE_URL);
  if (!response.ok) throw new DomainError(`module: ${response.status}`);
  let source: WebAssembly.WebAssemblyInstantiatedSource;
  try {
    source = await WebAssembly.instantiateStreaming(response.clone(), {});
  } catch {
    // A server that sends the module under another content type cannot stream it.
    source = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  }
  return source.instance.exports as unknown as Exports;
}

/** Fetch and compile the module; a failure is forgotten, so the next call tries again. */
export function loadDomain(): Promise<Exports> {
  loading ??= instantiate().catch((error: unknown) => {
    loading = null;
    throw error instanceof DomainError ? error : new DomainError(String(error));
  });
  return loading;
}

/** For tests: use this module instead of fetching one. */
export function setDomainModule(module: Promise<WebAssembly.Instance> | null) {
  loading = module ? module.then((instance) => instance.exports as unknown as Exports) : null;
}

const decoder = new TextDecoder();
const encoder = new TextEncoder();

/** Copy `bytes` in, run `run` on them, read the JSON it points at, and give both buffers back. */
function exchange(wasm: Exports, bytes: Uint8Array | Uint8ClampedArray, run: (ptr: number, len: number) => bigint): unknown {
  const ptr = wasm.fl_alloc(bytes.length) >>> 0;
  if (ptr === 0 && bytes.length > 0) throw new DomainError("out of memory");
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  const packed = BigInt.asUintN(64, run(ptr, bytes.length));
  wasm.fl_free(ptr, bytes.length);
  const outPtr = Number(packed >> 32n);
  const outLen = Number(packed & 0xffff_ffffn);
  if (outPtr === 0) throw new DomainError("no answer");
  // The memory may have grown during the call: the view is made after it.
  const text = decoder.decode(new Uint8Array(wasm.memory.buffer, outPtr, outLen));
  wasm.fl_free(outPtr, outLen);
  return JSON.parse(text) as unknown;
}

/**
 * „Ist es fertig?" by the function the service uses, over the catalogue sources of the job's version.
 * Throws a `DomainError` when the module is not there or refuses the input.
 */
export async function complete(files: readonly SourceFile[], job: string, facts: unknown, evidence: unknown): Promise<Completeness> {
  const wasm = await loadDomain();
  const answer = exchange(wasm, encoder.encode(JSON.stringify({ op: "complete", files, job, facts, evidence })), (ptr, len) => wasm.fl_call(ptr, len)) as
    | Completeness
    | { errors: unknown }
    | { refused: { sentence?: string } };
  if ("errors" in answer) throw new DomainError("the catalogue does not compile");
  if ("refused" in answer) throw new DomainError(answer.refused.sentence ?? "refused");
  return answer;
}

/** Check the device envelope before entering it in the visit draft. */
export async function validOpaque(value: string): Promise<boolean> {
  const wasm = await loadDomain();
  return exchange(wasm, encoder.encode(JSON.stringify({ op: "validate-opaque", value })), (ptr, len) => wasm.fl_call(ptr, len)) === true;
}

/**
 * Sharpness and brightness of RGBA pixels, by the function the service measures an upload with.
 * `null` when the picture is outside the sizes the measure takes, or the module cannot measure.
 */
export async function measure(rgba: Uint8Array | Uint8ClampedArray, width: number, height: number): Promise<Measure | null> {
  const wasm = await loadDomain();
  const run = wasm.fl_measure;
  if (!run) return null;
  const answer = exchange(wasm, rgba, (ptr, len) => run(ptr, len, width, height)) as Measure | { refused: unknown };
  return "refused" in answer ? null : answer;
}
