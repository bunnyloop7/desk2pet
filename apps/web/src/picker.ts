import { Renderer } from './renderer.ts';
import {
  MAX_PETS,
  PET_LOOKS,
  type DisplayInfo,
  type PetConfig,
  type PetInput,
  type PetLook,
} from './types.ts';
import { PetWasmClient } from './wasm.ts';

export interface PickerHandle {
  refresh(): void;
}

export function setupPetPicker(
  dialog: HTMLDialogElement,
  module: WebAssembly.Module,
  config: PetConfig,
  display: DisplayInfo,
  initial: PetLook,
  choose: (look: PetLook) => void,
  change: (together?: PetInput['together']) => void,
  labelFor: (look: PetLook) => string,
  addLabel: () => string,
  removeLabel: () => string,
): PickerHandle {
  const opener = document.querySelector<HTMLButtonElement>('#choose-pet')!;
  const current = document.querySelector<HTMLCanvasElement>('#current-pet')!;
  const grid = dialog.querySelector<HTMLElement>('#pet-grid')!;
  const friends = document.querySelector<HTMLButtonElement>('#friends')!;
  const actions = dialog.querySelector<HTMLElement>('#friend-actions')!;
  const rosterStrip = dialog.querySelector<HTMLElement>('#roster-strip')!;
  const count = document.querySelector<HTMLElement>('#pet-count')!;
  const title = dialog.querySelector<HTMLElement>('#pet-title')!;
  const addHint = dialog.querySelector<HTMLElement>('#add-label')!;
  const roster = (config.friends ??= []);
  const maxFriends = MAX_PETS - 1;
  let primaryLook: PetLook = initial;
  let adding = false;
  let selected: HTMLButtonElement;
  const cards = new Map<PetLook, { card: HTMLElement; main: HTMLButtonElement; badge: HTMLElement; addBtn: HTMLButtonElement }>();

  const syncUi = () => {
    const total = 1 + roster.length;
    count.textContent = `${total}/${MAX_PETS}`;
    actions.hidden = !adding || roster.length === 0;
    addHint.hidden = !adding || roster.length >= maxFriends;

    const counts = new Map<PetLook, number>();
    counts.set(primaryLook, 1);
    for (const look of roster) counts.set(look, (counts.get(look) ?? 0) + 1);

    for (const [look, item] of cards) {
      const n = counts.get(look) ?? 0;
      item.badge.textContent = n > 1 ? `×${n}` : '';
      item.badge.hidden = n <= 1;
      item.addBtn.disabled = roster.length >= maxFriends;
      item.addBtn.title = `${addLabel()}: ${labelFor(look)}`;
      item.addBtn.setAttribute('aria-label', `${addLabel()} ${labelFor(look)}`);
    }

    rosterStrip.replaceChildren();
    const lead = document.createElement('span');
    lead.className = 'roster-chip primary';
    lead.textContent = `★ ${labelFor(primaryLook)}`;
    rosterStrip.append(lead);
    roster.forEach((look, idx) => {
      const chip = document.createElement('span');
      chip.className = 'roster-chip';
      const name = document.createElement('span');
      name.textContent = labelFor(look);
      const rm = document.createElement('button');
      rm.type = 'button';
      rm.className = 'chip-remove';
      rm.textContent = '×';
      rm.title = `${removeLabel()}: ${labelFor(look)}`;
      rm.setAttribute('aria-label', `${removeLabel()} ${labelFor(look)}`);
      rm.addEventListener('click', () => {
        roster.splice(idx, 1);
        change();
        syncUi();
      });
      chip.append(name, rm);
      rosterStrip.append(chip);
    });
  };

  const update = (together?: PetInput['together'], close = true) => {
    change(together);
    syncUi();
    if (close) dialog.close();
  };

  actions.querySelector('#remove-friend')!.addEventListener('click', () => {
    roster.pop();
    update(undefined, false);
  });
  actions.querySelectorAll<HTMLButtonElement>('[data-together]').forEach((button) =>
    button.addEventListener('click', () => update(button.dataset.together as PetInput['together'], true)),
  );

  const select = (button: HTMLButtonElement, look: PetLook) => {
    selected?.setAttribute('aria-pressed', 'false');
    selected = button;
    primaryLook = look;
    selected.setAttribute('aria-pressed', 'true');
    opener.setAttribute('aria-describedby', selected.querySelector('span')!.id);
    const context = current.getContext('2d')!;
    context.clearRect(0, 0, current.width, current.height);
    context.drawImage(button.querySelector('canvas')!, 0, 0, current.width, current.height);
  };

  // Render once in an isolated engine. The picker never advances the live pet or its recording.
  const seed = 7n;
  const settings = { ...config, friends: [], size_px: 160, reduced_motion: true };
  const sample = PetWasmClient.create(module, seed, settings, [display]);
  try {
    for (const look of PET_LOOKS) {
      sample.updateConfig({ ...settings, look });
      sample.reset(seed);
      const portrait = sample.step({ now_ms: 1000, local_hour: 12, cursor: { x: -1000, y: -1000 }, commands: ['Sit'] });
      const card = document.createElement('div');
      card.className = 'pet-card';
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'pet-pick';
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
          if (roster.length < maxFriends) {
            roster.push(look);
            update(undefined, false);
          }
          return;
        }
        select(button, look);
        choose(look);
        syncUi();
        dialog.close();
      });

      const badge = document.createElement('span');
      badge.className = 'card-badge';
      badge.hidden = true;

      const addBtn = document.createElement('button');
      addBtn.type = 'button';
      addBtn.className = 'card-add';
      addBtn.textContent = '+';
      addBtn.addEventListener('click', (event) => {
        event.stopPropagation();
        if (roster.length < maxFriends) {
          roster.push(look);
          update(undefined, false);
        }
      });

      card.append(button, badge, addBtn);
      grid.append(card);
      cards.set(look, { card, main: button, badge, addBtn });
      if (look === initial) select(button, look);
    }
  } finally {
    sample.free();
  }

  grid.addEventListener('keydown', (event) => {
    if (!(event.target instanceof HTMLButtonElement) || !event.target.classList.contains('pet-pick')) return;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -3, ArrowDown: 3 }[event.key];
    if (!step) return;
    event.preventDefault();
    const choices = Array.from(grid.querySelectorAll<HTMLButtonElement>('button.pet-pick'));
    choices[choices.indexOf(event.target) + step]?.focus();
  });
  opener.disabled = friends.disabled = false;
  syncUi();

  const open = (group: boolean) => {
    adding = group;
    selected.setAttribute('aria-pressed', String(!group));
    title.textContent = (group ? friends : opener).querySelector('span')!.textContent;
    syncUi();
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
  return { refresh: syncUi };
}
