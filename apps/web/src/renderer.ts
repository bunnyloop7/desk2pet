import type { Color, Part, Rendered, Shape } from './types.ts';

const GROUND_OFFSET = 0.07;

const css = (color: Color) => `rgba(${color.r},${color.g},${color.b},${color.a})`;

function trace(ctx: CanvasRenderingContext2D, shape: Shape): void {
  switch (shape.type) {
    case 'capsule': {
      const angle = Math.atan2(shape.y2 - shape.y1, shape.x2 - shape.x1);
      ctx.arc(shape.x2, shape.y2, shape.radius, angle - Math.PI / 2, angle + Math.PI / 2);
      ctx.arc(shape.x1, shape.y1, shape.radius, angle + Math.PI / 2, angle + (Math.PI * 3) / 2);
      ctx.closePath();
      break;
    }
    case 'ellipse':
      ctx.ellipse(shape.cx, shape.cy, Math.abs(shape.rx), Math.abs(shape.ry), shape.rotation, 0, Math.PI * 2);
      break;
    case 'polygon':
    case 'polyline':
      shape.points.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
      if (shape.type === 'polygon') ctx.closePath();
      break;
    case 'arc':
      ctx.arc(shape.cx, shape.cy, shape.radius, shape.start, shape.end);
  }
}

export class Renderer {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private spritePack: Map<number, ImageBitmap> | null = null;
  private packVersion = 0;
  private last = '';
  private draws: number[] = [];

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d')!;
  }

  setSpritePack(frames: Map<number, ImageBitmap> | null): void {
    if (this.spritePack) {
      for (const bmp of this.spritePack.values()) bmp.close();
    }
    this.spritePack = frames;
    this.packVersion += 1;
    this.last = '';
  }

  resize(width: number, height: number): void {
    const ratio = window.devicePixelRatio || 1;
    this.canvas.width = Math.round(width * ratio);
    this.canvas.height = Math.round(height * ratio);
    this.ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    this.last = '';
  }

  drawPortrait(result: Rendered): void {
    const size = result.frame.size_px;
    this.resize(size, size);
    const position = { x: size / 2, y: size * (1 - GROUND_OFFSET) };
    this.draw({ ...result, step: { ...result.step, position, visible: true } });
  }

  drawsPerSecond(now: number): number {
    this.draws = this.draws.filter((at) => now - at < 1000);
    return this.draws.length;
  }

  draw(result: Rendered): boolean {
    const pets = [...(result.others ?? [])];
    pets.splice(result.focus ?? 0, 0, result);
    const key = result.step.visible ? JSON.stringify([
      this.packVersion,
      result.debug.sprite_frame ?? 0,
      pets.map(({ step, frame }) => [step.position, step.facing, step.hold?.swing_angle ?? 0, frame.size_px, frame.parts]),
      result.toy ?? null,
    ]) : 'hidden';
    if (key === this.last) return false;
    this.last = key;
    this.draws.push(performance.now());
    const ctx = this.ctx;
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    ctx.restore();
    if (!result.step.visible) return true;
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    for (let i = 0; i < pets.length; i += 1) {
      const { step, frame } = pets[i];
      if (i === 0 && this.spritePack && this.spritePack.size > 0) {
        const wanted = result.debug.sprite_frame ?? 1;
        const bmp = this.spritePack.get(wanted) ?? this.spritePack.get(1) ?? this.spritePack.values().next().value;
        if (bmp) {
          this.drawSprite(bmp, step, frame.size_px);
          continue;
        }
      }
      const x = step.position.x - frame.size_px / 2;
      const y = step.position.y - frame.size_px * (1 - GROUND_OFFSET);
      for (const part of [...frame.parts].sort((a, b) => a.z_index - b.z_index)) this.part(part, x, y);
    }
    if (result.toy) this.drawToy(result.toy);
    ctx.globalAlpha = 1;
    return true;
  }

  private drawSprite(bmp: ImageBitmap, step: Rendered['step'], size: number): void {
    const ctx = this.ctx;
    const x = step.position.x;
    const y = step.position.y;
    const swing = step.hold?.swing_angle ?? 0;
    const flip = step.facing === 'Right' ? -1 : 1;
    const scale = (size * 0.9) / Math.max(bmp.width, bmp.height, 1);
    const w = bmp.width * scale;
    const h = bmp.height * scale;
    ctx.save();
    ctx.translate(x, step.hold ? y - size * 0.48 : y);
    ctx.rotate(swing);
    ctx.scale(flip, 1);
    ctx.drawImage(bmp, -w / 2, step.hold ? -h * 0.45 : -h, w, h);
    ctx.restore();
  }

  private drawToy(toy: NonNullable<Rendered['toy']>): void {
    const ctx = this.ctx;
    const { x, y } = toy.position;
    const r = toy.radius;
    ctx.save();
    ctx.translate(x, y);
    ctx.fillStyle = 'rgba(31,24,27,0.22)';
    ctx.beginPath();
    ctx.ellipse(0, r * 0.85, r * 0.78, r * 0.22, 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#e8685c';
    ctx.strokeStyle = '#4b2427';
    ctx.lineWidth = Math.max(1.5, Math.min(3, r * 0.14));
    ctx.beginPath();
    ctx.arc(0, 0, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.strokeStyle = '#bf443c';
    ctx.lineWidth = Math.max(1.2, Math.min(2.4, r * 0.11));
    for (let i = 0; i < 3; i += 1) {
      const a = toy.rotation + i * ((Math.PI * 2) / 3);
      const s = Math.sin(a);
      const c = Math.cos(a);
      ctx.beginPath();
      ctx.moveTo(-r * 0.65 * c - r * 0.28 * s, -r * 0.65 * s + r * 0.28 * c);
      ctx.quadraticCurveTo(0, -r * 0.18 * c, r * 0.65 * c - r * 0.12 * s, r * 0.65 * s + r * 0.12 * c);
      ctx.stroke();
    }
    ctx.fillStyle = 'rgba(246,154,139,0.75)';
    ctx.beginPath();
    ctx.ellipse(-r * 0.3, -r * 0.32, r * 0.24, r * 0.15, -0.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }

  private part(part: Part, x: number, y: number): void {
    if (part.alpha <= 0) return;
    const ctx = this.ctx;
    const spread = Math.sqrt(Math.abs(part.scale_x * part.scale_y));
    ctx.globalAlpha = part.alpha;
    for (const shape of part.shapes) {
      ctx.save();
      ctx.translate(x + part.x, y + part.y);
      ctx.rotate(part.rotation_rad);
      ctx.scale(part.scale_x, part.scale_y);
      ctx.beginPath();
      trace(ctx, shape);
      ctx.restore();
      if (shape.fill && shape.fill.a > 0) {
        ctx.fillStyle = css(shape.fill);
        ctx.fill();
      }
      if (shape.stroke && shape.stroke.a > 0 && shape.stroke_width * spread > 0) {
        ctx.strokeStyle = css(shape.stroke);
        ctx.lineWidth = shape.stroke_width * spread;
        ctx.stroke();
      }
    }
  }
}
