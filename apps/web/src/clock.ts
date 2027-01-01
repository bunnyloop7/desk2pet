export class PlaygroundClock {
  private hiddenAt: number | null = null;
  private paused = 0;

  setHidden(hidden: boolean, at = performance.now()): void {
    if (hidden) {
      this.hiddenAt ??= at;
    } else if (this.hiddenAt !== null) {
      this.paused += at - this.hiddenAt;
      this.hiddenAt = null;
    }
  }

  now(at = performance.now()): number {
    return (this.hiddenAt ?? at) - this.paused;
  }
}
