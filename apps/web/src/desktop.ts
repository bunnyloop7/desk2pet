import type { Key } from './i18n.ts';
import type { Rect, WindowEvent, WindowSnapshot } from './types.ts';

export interface MockWindow {
  id: number;
  title: Key;
  owner: string;
  rect: Rect;
  restored: Rect | null;
  minimized: boolean;
  closed: boolean;
  element: HTMLElement;
}

export interface DesktopHooks {
  changed(id: number, event: WindowEvent | null): void;
  raised(id: number): void;
}

const MIN_WIDTH = 220;
const MIN_HEIGHT = 150;

export class Desktop {
  readonly windows: MockWindow[];
  private order: number[];
  private area: Rect = { x: 0, y: 0, width: 0, height: 0 };
  private readonly hooks: DesktopHooks;
  private readonly pills: HTMLElement;
  private readonly restore: HTMLButtonElement;

  constructor(root: HTMLElement, hooks: DesktopHooks) {
    this.hooks = hooks;
    this.pills = document.querySelector('#pills')!;
    this.restore = document.querySelector('#restore')!;
    this.windows = [
      this.build(root, 1, 'window.notes', 'Notes', '<textarea data-i18n-placeholder="notes.placeholder" spellcheck="false"></textarea>'),
      this.build(root, 2, 'window.work', 'Workspace', '<div class="sketch"><svg viewBox="0 0 200 120" aria-hidden="true"><circle cx="100" cy="60" r="46"/><path d="M100 60V28M100 60l24 14M20 108c30-22 52 8 84-8s50-10 76 0"/></svg><p data-i18n="work.caption"></p></div>'),
    ];
    this.order = [1, 2];
    this.restore.addEventListener('click', () => {
      for (const win of this.windows) if (win.closed || win.minimized) this.show(win);
    });
  }

  layout(area: Rect): void {
    const first = this.area.width === 0;
    this.area = area;
    if (first) {
      const width = Math.min(380, area.width * 0.46);
      const height = Math.min(260, area.height * 0.46);
      this.windows[0].rect = { x: area.width * 0.07, y: area.y + area.height * 0.34, width, height };
      this.windows[1].rect = { x: area.width * 0.55, y: area.y + area.height * 0.2, width: Math.min(width, area.width * 0.4), height };
    }
    for (const win of this.windows) {
      if (win.restored) win.rect = { ...area };
      else {
        win.rect.width = Math.min(win.rect.width, area.width);
        win.rect.height = Math.min(win.rect.height, area.height);
        win.rect.x = Math.max(0, Math.min(win.rect.x, area.width - win.rect.width));
        win.rect.y = Math.max(area.y, Math.min(win.rect.y, area.y + area.height - 40));
      }
    }
    this.render();
  }

  snapshot(): WindowSnapshot[] {
    return this.windows
      .filter((win) => !win.closed)
      .map((win) => ({
        id: win.id,
        owner_name: win.owner,
        bounds: { ...win.rect },
        z_order: this.order.indexOf(win.id),
        is_visible: !win.minimized,
        is_minimized: win.minimized,
        is_maximized: win.restored !== null,
        is_transparent: false,
        alpha: 1,
        is_click_through: false,
        is_on_current_desktop: true,
        is_self: false,
        is_regular_app: true,
        is_cloaked: false,
      }));
  }

  activeRect(): Rect | null {
    const front = this.order.map((id) => this.get(id)).find((win) => !win.closed && !win.minimized);
    return front ? { ...front.rect } : null;
  }

  owner(id: number): string {
    return this.get(id).owner;
  }

  private get(id: number): MockWindow {
    return this.windows.find((win) => win.id === id)!;
  }

  private raise(win: MockWindow): void {
    if (this.order[0] === win.id) return;
    this.order = [win.id, ...this.order.filter((id) => id !== win.id)];
    this.render();
    this.hooks.raised(win.id);
  }

  private show(win: MockWindow): void {
    win.closed = false;
    win.minimized = false;
    this.raise(win);
    this.render();
    this.hooks.changed(win.id, null);
  }

  private act(win: MockWindow, action: string): void {
    if (action === 'close') {
      win.closed = true;
      this.render();
      this.hooks.changed(win.id, 'Closed');
    } else if (action === 'minimize') {
      win.minimized = true;
      this.render();
      this.hooks.changed(win.id, 'Minimized');
    } else if (win.restored) {
      win.rect = win.restored;
      win.restored = null;
      this.render();
      this.hooks.changed(win.id, { Resized: { ...win.rect } });
    } else {
      win.restored = win.rect;
      win.rect = { ...this.area };
      this.raise(win);
      this.render();
      this.hooks.changed(win.id, 'Maximized');
    }
  }

  private render(): void {
    for (const win of this.windows) {
      const { style } = win.element;
      win.element.hidden = win.closed || win.minimized;
      style.transform = `translate(${win.rect.x}px, ${win.rect.y}px)`;
      style.width = `${win.rect.width}px`;
      style.height = `${win.rect.height}px`;
      style.zIndex = String(10 - this.order.indexOf(win.id));
      win.element.classList.toggle('front', this.order[0] === win.id);
    }
    const away = this.windows.filter((win) => win.closed || win.minimized);
    this.restore.hidden = away.length === 0;
    this.pills.replaceChildren(
      ...this.windows.map((win) => {
        const pill = document.createElement('button');
        pill.type = 'button';
        pill.className = 'pill';
        pill.classList.toggle('away', win.closed || win.minimized);
        pill.dataset.i18n = win.title;
        pill.textContent = document.querySelector(`[data-window="${win.id}"] .title`)?.textContent ?? '';
        pill.addEventListener('click', () => this.show(win));
        return pill;
      }),
    );
  }

  private build(root: HTMLElement, id: number, title: Key, owner: string, body: string): MockWindow {
    const element = document.createElement('section');
    element.className = 'window';
    element.dataset.window = String(id);
    element.innerHTML = `
      <header>
        <div class="lights">
          <button type="button" data-act="close" data-i18n-label="window.close"></button>
          <button type="button" data-act="minimize" data-i18n-label="window.minimize"></button>
          <button type="button" data-act="maximize" data-i18n-label="window.maximize"></button>
        </div>
        <span class="title" data-i18n="${title}"></span>
      </header>
      <div class="body">${body}</div>
      <div class="resize" data-i18n-label="window.resize"></div>`;
    root.append(element);
    const win: MockWindow = { id, title, owner, element, rect: { x: 0, y: 0, width: 0, height: 0 }, restored: null, minimized: false, closed: false };
    element.addEventListener('pointerdown', () => this.raise(win));
    element.querySelectorAll<HTMLButtonElement>('[data-act]').forEach((button) =>
      button.addEventListener('click', () => this.act(win, button.dataset.act!)),
    );
    this.drag(element.querySelector('header')!, win, false);
    this.drag(element.querySelector('.resize')!, win, true);
    return win;
  }

  private drag(handle: HTMLElement, win: MockWindow, resizing: boolean): void {
    handle.addEventListener('pointerdown', (down) => {
      if (down.button !== 0 || win.restored || (down.target as HTMLElement).closest('button')) return;
      down.preventDefault();
      handle.setPointerCapture(down.pointerId);
      const start = { ...win.rect };
      let at = down.timeStamp;
      const move = (event: PointerEvent) => {
        const dx = event.clientX - down.clientX;
        const dy = event.clientY - down.clientY;
        if (resizing) {
          win.rect.width = Math.max(MIN_WIDTH, start.width + dx);
          win.rect.height = Math.max(MIN_HEIGHT, start.height + dy);
          this.render();
          this.hooks.changed(win.id, { Resized: { ...win.rect } });
          return;
        }
        const x = Math.max(40 - start.width, Math.min(this.area.width - 40, start.x + dx));
        const y = Math.max(this.area.y, Math.min(this.area.y + this.area.height - 32, start.y + dy));
        const moved = { dx: x - win.rect.x, dy: y - win.rect.y };
        const seconds = Math.max(event.timeStamp - at, 8) / 1000;
        at = event.timeStamp;
        win.rect.x = x;
        win.rect.y = y;
        this.render();
        this.hooks.changed(win.id, { Moved: { ...moved, speed_px_s: Math.hypot(moved.dx, moved.dy) / seconds } });
      };
      const end = () => {
        handle.removeEventListener('pointermove', move);
        handle.removeEventListener('lostpointercapture', end);
      };
      handle.addEventListener('pointermove', move);
      handle.addEventListener('lostpointercapture', end);
    });
  }
}
