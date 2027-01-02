import type { SoundCue } from './types.ts';

export class PetAudio {
  private ctx: AudioContext | null = null;

  private ensure(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    const Ctor = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctor) return null;
    if (!this.ctx) {
      try {
        this.ctx = new Ctor();
      } catch {
        return null;
      }
    }
    if (this.ctx.state === 'suspended') {
      void this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  private tone(ctx: AudioContext, delay: number, duration: number, f0: number, f1: number, gainPeak: number): void {
    const start = ctx.currentTime + delay;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(f0, start);
    osc.frequency.linearRampToValueAtTime(f1, start + duration);
    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.linearRampToValueAtTime(gainPeak, start + Math.min(0.02, duration * 0.25));
    gain.gain.exponentialRampToValueAtTime(0.0001, start + duration);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(start);
    osc.stop(start + duration + 0.01);
  }

  play(cue: SoundCue): void {
    const ctx = this.ensure();
    if (!ctx) return;
    if (cue === 'land') {
      this.tone(ctx, 0, 0.075, 165, 78, 0.08);
      return;
    }
    if (cue === 'summon') {
      this.tone(ctx, 0, 0.11, 523.25, 523.25, 0.07);
      this.tone(ctx, 0.09, 0.14, 659.25, 659.25, 0.08);
      return;
    }
    if (cue === 'focus_done') {
      this.tone(ctx, 0, 0.16, 523.25, 523.25, 0.07);
      this.tone(ctx, 0.12, 0.18, 659.25, 659.25, 0.07);
      this.tone(ctx, 0.24, 0.25, 783.99, 783.99, 0.07);
      return;
    }
    if ('stroke' in cue) {
      const pitch: Record<string, [number, number]> = {
        cat: [142, 152],
        dog: [330, 440],
        rabbit: [630, 760],
        fox: [520, 760],
        bear: [118, 134],
        hamster: [880, 1120],
      };
      const [f0, f1] = pitch[cue.stroke] ?? [320, 420];
      this.tone(ctx, 0, 0.16, f0, f1, 0.07);
      return;
    }
    if ('paw_tap' in cue) {
      const base: Record<string, number> = {
        cat: 540,
        dog: 390,
        rabbit: 640,
        fox: 610,
        bear: 260,
        hamster: 860,
      };
      const f = base[cue.paw_tap] ?? 500;
      this.tone(ctx, 0, 0.075, f, f * 1.24, 0.07);
      return;
    }
    if ('grab' in cue) {
      const pitch: Record<string, [number, number]> = {
        cat: [460, 650],
        dog: [310, 440],
        rabbit: [560, 720],
        fox: [520, 780],
        bear: [200, 265],
        hamster: [780, 1040],
      };
      const [f0, f1] = pitch[cue.grab] ?? [420, 600];
      this.tone(ctx, 0, 0.11, f0, f1, 0.07);
    }
  }
}
