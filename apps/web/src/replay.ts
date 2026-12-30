import type { PetConfig, PetInput, Rendered } from './types.ts';
import { PetWasmClient, type Snapshot } from './wasm.ts';

export const MAX_FRAMES = 360;

export interface ReplayFrame {
  input: PetInput;
  config?: PetConfig;
}

export interface Recording {
  base: Snapshot;
  frames: ReplayFrame[];
}

export function applyFrame(client: PetWasmClient, frame: ReplayFrame): Rendered {
  if (frame.config) client.updateConfig(frame.config);
  return client.step(frame.input);
}

export class Recorder {
  private base: PetWasmClient;
  private frames: ReplayFrame[] = [];

  constructor(live: PetWasmClient) {
    this.base = PetWasmClient.restore(live.snapshot());
  }

  push(frame: ReplayFrame): void {
    this.frames.push(structuredClone(frame));
    if (this.frames.length > MAX_FRAMES) applyFrame(this.base, this.frames.shift()!);
  }

  finish(): Recording {
    return { base: this.base.snapshot(), frames: this.frames.slice() };
  }
}

export class ReplaySession {
  readonly recording: Recording;
  index = 0;
  current: Rendered;
  private client: PetWasmClient;

  constructor(recording: Recording) {
    if (!recording.frames.length) throw new Error('empty recording');
    this.recording = recording;
    this.client = PetWasmClient.restore(recording.base);
    this.current = applyFrame(this.client, recording.frames[0]);
  }

  get length(): number {
    return this.recording.frames.length;
  }

  seek(target: number): Rendered {
    const goal = Math.max(0, Math.min(this.length - 1, target));
    if (goal < this.index) {
      this.client = PetWasmClient.restore(this.recording.base);
      this.current = applyFrame(this.client, this.recording.frames[0]);
      this.index = 0;
    }
    while (this.index < goal) this.current = applyFrame(this.client, this.recording.frames[++this.index]);
    return this.current;
  }

  timeAt(index: number): number {
    return this.recording.frames[index].input.now_ms;
  }
}
