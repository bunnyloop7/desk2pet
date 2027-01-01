import { Renderer } from './renderer.ts';
import { PET_LOOKS, type DisplayInfo, type PetConfig, type PetLook, type PetInput } from './types.ts';
import { PetWasmClient } from './wasm.ts';

export function setupPetPicker(
  dialog: HTMLDialogElement,
  module: WebAssembly.Module,
  config: PetConfig,
  display: DisplayInfo,
  initial: PetLook,
  choose: (look: PetLook) => void,
  change: (together?: PetInput['together']) => void,
): void {
  const opener = document.querySelector<HTMLButtonElement>('#choose-pet')!;
  const current = document.querySelector<HTMLCanvasElement>('#current-pet')!;
  const grid = dialog.querySelector<HTMLElement>('#pet-grid')!;
  const friends = document.querySelector<HTMLButtonElement>('#friends')!;
  const actions = dialog.querySelector<HTMLElement>('#friend-actions')!;
  const count = document.querySelector<HTMLElement>('#pet-count')!;
  const title = dialog.querySelector<HTMLElement>('#pet-title')!;
  const roster = config.friends ??= [];
  const update = (together?: PetInput['together']) => {
    count.textContent = String(1 + roster.length) + '/5';
    change(together);
    dialog.close();
  };
  actions.querySelector('#remove-friend')!.addEventListener('click', () => {
    roster.pop();
    update();
  });
  actions.querySelectorAll<HTMLButtonElement>('[data-together]').forEach((button) =>
    button.addEventListener('click', () => update(button.dataset.together as PetInput['together'])));
  let adding = false;
  let selected: HTMLButtonElement;
  const select = (button: HTMLButtonElement) => {
    selected?.setAttribute('aria-pressed', 'false');
    selected = button;
    selected.setAttribute('aria-pressed', 'true');
    opener.setAttribute('aria-describedby', selected.querySelector('span')!.id);
    const context = current.getContext('2d')!;
    context.clearRect(0, 0, current.width, current.height);
    context.drawImage(button.querySelector('canvas')!, 0, 0, current.width, current.height);
  };

  // Render once in an isolated engine. The picker never advances the live pet or its recording.
  const seed = 7n;
  const settings = { ...config, size_px: 160, reduced_motion: true };
  const sample = PetWasmClient.create(module, seed, settings, [display]);
  try {
    for (const look of PET_LOOKS) {
      sample.updateConfig({ ...settings, look });
      sample.reset(seed);
      const portrait = sample.step({ now_ms: 1000, local_hour: 12, cursor: { x: -1000, y: -1000 }, commands: ['Sit'] });
      const button = document.createElement('button');
      button.type = 'button';
      button.setAttribute('aria-pressed', 'false');
      const canvas = document.createElement('canvas');
      canvas.setAttribute('aria-hidden', 'true');
      new Renderer(canvas).drawPortrait(portrait);
      const label = document.createElement('span');
      label.id = `pet-${look}`;
      label.dataset.i18n = `pet.${look}`;
      button.setAttribute('aria-labelledby', label.id);
      button.append(canvas, label);
      button.addEventListener('click', () => {
        if (adding) {
          if (roster.length < 4) roster.push(look);
          update();
          return;
        }
        select(button);
        choose(look);
        dialog.close();
      });
      grid.append(button);
      if (look === initial) select(button);
    }
  } finally {
    sample.free();
  }

  grid.addEventListener('keydown', (event) => {
    if (!(event.target instanceof HTMLButtonElement)) return;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -3, ArrowDown: 3 }[event.key];
    if (!step) return;
    event.preventDefault();
    const choices = Array.from(grid.querySelectorAll('button'));
    choices[choices.indexOf(event.target) + step]?.focus();
  });
  opener.disabled = friends.disabled = false;
  const open = (group: boolean) => {
    adding = group;
    actions.hidden = !group || !roster.length;
    grid.hidden = group && roster.length >= 4;
    selected.setAttribute('aria-pressed', String(!group));
    title.textContent = (group ? friends : opener).querySelector('span')!.textContent;
    dialog.querySelector<HTMLElement>('#add-label')!.hidden = !group || grid.hidden;
    dialog.showModal();
    if (!group) selected.focus();
    else (actions.hidden ? grid : actions).querySelector('button')!.focus();
  };
  opener.addEventListener('click', () => open(false));
  friends.addEventListener('click', () => open(true));
  dialog.querySelector('#close-picker')!.addEventListener('click', () => dialog.close());
  dialog.addEventListener('click', (event) => {
    if (event.target === dialog) dialog.close();
  });
}
