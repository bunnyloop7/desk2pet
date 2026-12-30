import type { DisplayInfo, PetConfig, PetInput, Rendered } from './types.ts';

const ABI_VERSION = 1;

interface Exports {
  memory: WebAssembly.Memory;
  d2p_abi_version(): number;
  d2p_alloc(len: number): number;
  d2p_dealloc(ptr: number, len: number): void;
  d2p_buffer_free(ptr: number, len: number): void;
  d2p_engine_new(seed: bigint, config: number, configLen: number, displays: number, displaysLen: number): number;
  d2p_engine_free(handle: number): void;
  d2p_engine_step_and_render_json(handle: number, input: number, inputLen: number, outLen: number): number;
  d2p_engine_update_config_json(handle: number, config: number, configLen: number): number;
  d2p_engine_reset(handle: number, seed: bigint): number;
}

export interface Snapshot {
  module: WebAssembly.Module;
  memory: Uint8Array;
  handle: number;
}

export async function loadModule(source: Response | Promise<Response> | BufferSource): Promise<WebAssembly.Module> {
  if (ArrayBuffer.isView(source) || source instanceof ArrayBuffer) return WebAssembly.compile(source);
  const response = await source;
  if (!response.ok) throw new Error(`wasm fetch failed: ${response.status}`);
  const fallback = response.clone();
  try {
    return (await WebAssembly.instantiateStreaming(response, {})).module;
  } catch {
    return WebAssembly.compile(await fallback.arrayBuffer());
  }
}

export class PetWasmClient {
  private readonly module: WebAssembly.Module;
  private readonly exports: Exports;
  private handle = 0;

  private constructor(module: WebAssembly.Module) {
    this.module = module;
    this.exports = new WebAssembly.Instance(module, {}).exports as unknown as Exports;
    const version = this.exports.d2p_abi_version();
    if (version !== ABI_VERSION) throw new Error(`unsupported ABI ${version}`);
  }

  static create(module: WebAssembly.Module, seed: bigint, config: PetConfig, displays: DisplayInfo[]): PetWasmClient {
    const client = new PetWasmClient(module);
    client.withJson(config, (configPtr, configLen) =>
      client.withJson(displays, (displaysPtr, displaysLen) => {
        client.handle = client.exports.d2p_engine_new(seed, configPtr, configLen, displaysPtr, displaysLen);
      }),
    );
    if (!client.handle) throw new Error('engine creation failed');
    return client;
  }

  static restore(snapshot: Snapshot): PetWasmClient {
    const client = new PetWasmClient(snapshot.module);
    const { memory } = client.exports;
    const missing = snapshot.memory.length - memory.buffer.byteLength;
    if (missing > 0) memory.grow(missing / 65536);
    new Uint8Array(memory.buffer).set(snapshot.memory);
    client.handle = snapshot.handle;
    return client;
  }

  snapshot(): Snapshot {
    return { module: this.module, memory: new Uint8Array(this.exports.memory.buffer).slice(), handle: this.live() };
  }

  step(input: PetInput): Rendered {
    const handle = this.live();
    return this.withJson(input, (ptr, len) => {
      const outLenPtr = this.alloc(4);
      try {
        const out = this.exports.d2p_engine_step_and_render_json(handle, ptr, len, outLenPtr);
        const outLen = new DataView(this.exports.memory.buffer).getUint32(outLenPtr, true);
        if (!out) throw new Error('step failed');
        try {
          const text = new TextDecoder().decode(new Uint8Array(this.exports.memory.buffer, out, outLen));
          const result = JSON.parse(text) as Rendered & { error?: string };
          if (result.error) throw new Error(result.error);
          return result;
        } finally {
          this.exports.d2p_buffer_free(out, outLen);
        }
      } finally {
        this.exports.d2p_dealloc(outLenPtr, 4);
      }
    });
  }

  updateConfig(config: PetConfig): void {
    const handle = this.live();
    const status = this.withJson(config, (ptr, len) => this.exports.d2p_engine_update_config_json(handle, ptr, len));
    if (status !== 0) throw new Error(`config rejected: ${status}`);
  }

  reset(seed: bigint): void {
    const status = this.exports.d2p_engine_reset(this.live(), seed);
    if (status !== 0) throw new Error(`reset failed: ${status}`);
  }

  get memoryBytes(): number {
    return this.exports.memory.buffer.byteLength;
  }

  free(): void {
    if (this.handle) this.exports.d2p_engine_free(this.handle);
    this.handle = 0;
  }

  private live(): number {
    if (!this.handle) throw new Error('engine already freed');
    return this.handle;
  }

  private alloc(len: number): number {
    const ptr = this.exports.d2p_alloc(len);
    if (!ptr) throw new Error('wasm allocation failed');
    return ptr;
  }

  private withJson<T>(value: unknown, use: (ptr: number, len: number) => T): T {
    const bytes = new TextEncoder().encode(JSON.stringify(value));
    const ptr = this.alloc(bytes.length);
    try {
      new Uint8Array(this.exports.memory.buffer).set(bytes, ptr);
      return use(ptr, bytes.length);
    } finally {
      this.exports.d2p_dealloc(ptr, bytes.length);
    }
  }
}
