import './style.css';
import { PetAudio } from './audio.ts';
import { PlaygroundClock } from './clock.ts';
import { Desktop } from './desktop.ts';
import { dictionaries, type Key, type Lang } from './i18n.ts';
import { setupPetPicker } from './picker.ts';
import { MAX_PETS, PET_LOOKS, PET_SIZE, petSize, type PetLook } from './types.ts';
import { Renderer } from './renderer.ts';
import { Recorder, ReplaySession, type Recording } from './replay.ts';
import type { ActionKind, DisplayInfo, FocusCommand, InputEvent, PetCommand, PetConfig, PetInput, Point, Rendered, WindowEvent } from './types.ts';
import { loadModule, PetWasmClient, validateSpritePack } from './wasm.ts';

const SEED = 20240611n;
const TASKBAR = 48;
const LURE_RADIUS = 280;
const RAMP_MS = 1000;
const HIDE_MS = 30_000;
const AIRBORNE: ActionKind[] = ['Fly', 'Jump', 'Land', 'Splat'];

const $ = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;

function stored(key: string): string | null {
  try {
    return localStorage.getItem(`desk2pet.${key}`);
  } catch {
    return null;
  }
}

function store(key: string, value: string): void {
  try {
    localStorage.setItem(`desk2pet.${key}`, value);
  } catch {
    return;
  }
}

let lang: Lang = (stored('lang') as Lang | null) ?? (navigator.language.startsWith('ko') ? 'ko' : 'en');
if (!(lang in dictionaries)) lang = 'en';
const t = (key: Key) => dictionaries[lang][key];

function translate(): void {
  $('.size-control').title = t('pet.sizeHelp');
  document.documentElement.lang = lang;
  document.title = t('app.title');
  for (const node of document.querySelectorAll<HTMLElement>('[data-i18n]')) node.textContent = t(node.dataset.i18n as Key);
  for (const node of document.querySelectorAll<HTMLElement>('[data-i18n-label]')) {
    node.setAttribute('aria-label', t(node.dataset.i18nLabel as Key));
    node.title = t(node.dataset.i18nLabel as Key);
  }
  for (const node of document.querySelectorAll<HTMLTextAreaElement>('[data-i18n-placeholder]')) {
    node.placeholder = t(node.dataset.i18nPlaceholder as Key);
  }
}

async function start(): Promise<void> {
  const module = await loadModule(fetch(`${import.meta.env.BASE_URL}pet_ffi.wasm`));
  const stage = $('#stage');
  const toolbar = $('#toolbar');
  const drawer = $('#drawer');
  const menu = $('#menu');
  const renderer = new Renderer($<HTMLCanvasElement>('#pet'));
  const audio = new PetAudio();
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const size = $<HTMLInputElement>('#pet-size');
  const readout = $<HTMLOutputElement>('#size-value');
  const initialSize = petSize(stored('size'));
  size.min = String(PET_SIZE.min);
  size.max = String(PET_SIZE.max);
  const showSize = (px: number) => {
    size.value = String(px);
    readout.value = `${px} px`;
    size.setAttribute('aria-valuetext', readout.value);
  };
  showSize(initialSize);
  const savedLook = stored('look');
  const initialLook = PET_LOOKS.find((look) => look === savedLook) ?? 'ink';
  const savedFriends = (() => {
    try {
      const parsed = JSON.parse(stored('friends') ?? '[]');
      if (!Array.isArray(parsed)) return [] as PetLook[];
      return parsed
        .filter((item): item is PetLook => typeof item === 'string' && (PET_LOOKS as readonly string[]).includes(item))
        .slice(0, MAX_PETS - 1);
    } catch {
      return [] as PetLook[];
    }
  })();
  const initialDirectGrab = stored('directGrab') !== '0';
  const initialSound = stored('sound') === '1';
  const config: PetConfig = {
    look: initialLook,
    friends: savedFriends,
    activity_range: 'normal',
    liveliness: 'normal',
    size_px: initialSize,
    sound_enabled: initialSound,
    reduced_motion: reduced.matches,
    on_battery: false,
    direct_grab: initialDirectGrab,
    excluded_apps: [],
    convention: 'mac_os',
  };

  const clock = new PlaygroundClock();
  const pointer = { x: -1000, y: -1000, down: false, shift: false, movedAt: -RAMP_MS };
  let events: InputEvent[] = [];
  let targetedWindowEvents: [number, WindowEvent][] = [];
  let commands: PetCommand[] = [];
  let together: PetInput['together'];
  let focusCommand: FocusCommand | undefined;
  let tossToy: Point | undefined;
  let windowsDirty = true;
  let displaysDirty = false;
  let configDirty = false;
  let summon = false;
  let hide = false;
  let inputLost = false;
  let hour = 'auto';
  let watched = new Set<number>();
  let consumed = false;
  let raf = 0;
  let timer = 0;
  let readoutTimer = 0;
  let resting = false;
  let last: Rendered;
  let recording: { recorder: Recorder; manual: boolean; held: boolean; thrown: boolean } | null = null;
  let lastClip: (Recording & { thrown: boolean }) | null = null;
  let replay: ReplaySession | null = null;
  let replayRaf = 0;
  let replayClock = 0;
  let speed = 1;

  const display = (): DisplayInfo => {
    const width = stage.clientWidth;
    const height = stage.clientHeight;
    const top = Math.ceil(toolbar.getBoundingClientRect().bottom) + 4;
    return {
      display_id: 'stage',
      frame: { x: 0, y: 0, width, height },
      work_area: { x: 0, y: top, width, height: Math.max(config.size_px, height - top - TASKBAR) },
      dock_rect: { x: 0, y: height - TASKBAR, width, height: TASKBAR },
      scale_factor: window.devicePixelRatio || 1,
      refresh_hz: 60,
      is_primary: true,
      notch_inset_top: 0,
    };
  };

  const press = () => {
    for (const button of toolbar.querySelectorAll<HTMLButtonElement>('[data-set]')) {
      const value = button.dataset.set === 'lang' ? lang : button.dataset.set === 'range' ? config.activity_range : config.liveliness;
      button.setAttribute('aria-pressed', String(button.value === value));
    }
    $('#battery').setAttribute('aria-pressed', String(config.on_battery));
    $('#sound').setAttribute('aria-pressed', String(Boolean(config.sound_enabled)));
    $('#direct-grab').setAttribute('aria-pressed', String(Boolean(config.direct_grab)));
  };
  const desktop = new Desktop($('#windows'), {
    changed(id, event) {
      windowsDirty = true;
      if (event && watched.has(id)) targetedWindowEvents.push([id, event]);
      wake();
    },
    raised() {
      windowsDirty = true;
      if (watched.size > 0 && last) {
        const rect = desktop.snapshot();
        for (const id of watched) {
          const perch = rect.find((win) => win.id === id);
          if (!perch) continue;
          const { x, y } = last.debug.support ?? last.step.position;
          const covered = rect.some((win) => !win.parent_window_id && win.z_order < perch.z_order && !win.is_minimized
            && x >= win.bounds.x && x < win.bounds.x + win.bounds.width
            && y >= win.bounds.y && y < win.bounds.y + win.bounds.height);
          if (covered) targetedWindowEvents.push([id, 'Occluded']);
        }
      }
      wake();
    },
  });

  translate();
  press();
  desktop.layout(display().work_area);
  const picker = $<HTMLDialogElement>('#pet-picker');
  const pickerHandle = setupPetPicker(
    picker,
    module,
    config,
    display(),
    initialLook,
    (look) => {
      leaveReplay();
      renderer.setSpritePack(null);
      $<HTMLButtonElement>('#pack-clear').hidden = true;
      $('#pack-status').textContent = t('pack.rights');
      config.look = look;
      store('look', look);
      reconfigure();
    },
    (action) => {
      leaveReplay();
      store('friends', JSON.stringify(config.friends ?? []));
      together = action;
      if (action) wake();
      else reconfigure();
    },
    (look) => t(`pet.${look}` as Key),
    () => t('pet.addOne'),
    () => t('pet.removeOne'),
  );
  translate();
  pickerHandle.refresh();
  renderer.resize(stage.clientWidth, stage.clientHeight);
  const engine = PetWasmClient.create(module, SEED, config, [display()]);

  const localHour = () => (hour === 'auto' ? new Date().getHours() : Number(hour));
  const overPet = () => {
    const { position } = last.step;
    return last.step.visible && pointer.x >= position.x - config.size_px / 2 && pointer.x < position.x + config.size_px / 2
      && pointer.y >= position.y - config.size_px && pointer.y < position.y;
  };

  function liveStep(): Rendered {
    const input: PetInput = {
      now_ms: Math.round(clock.now()),
      local_hour: localHour(),
      cursor: { x: pointer.x, y: pointer.y },
      primary_down: pointer.down,
      shift_down: pointer.shift,
      input_lost: inputLost,
      events,
      targeted_window_events: targetedWindowEvents,
      active_window: desktop.activeRect(),
      pointed_box: desktop.pointedBox(pointer.x, pointer.y),
      summon,
      hide,
      commands,
      together,
      focus_command: focusCommand,
      toss_toy: tossToy,
    };
    if (windowsDirty) input.windows = desktop.snapshot();
    if (displaysDirty) input.displays_changed = [display()];
    const changed = configDirty ? structuredClone(config) : undefined;
    events = [];
    targetedWindowEvents = [];
    commands = [];
    together = undefined;
    focusCommand = undefined;
    tossToy = undefined;
    windowsDirty = displaysDirty = configDirty = summon = hide = inputLost = false;

    if (!recording && input.events!.includes('PrimaryDown') && last?.step.input_window_enabled && overPet()) {
      recording = { recorder: new Recorder(engine), manual: false, held: false, thrown: false };
    }
    if (changed) engine.updateConfig(changed);
    const result = engine.step(input);
    const { step, debug } = result;
    watched = new Set(debug.watched_windows ?? []);
    for (const request of step.requests) {
      if (request === 'QueryWindowList') windowsDirty = true;
      else if (typeof request === 'object' && 'WatchWindow' in request) watched.add(request.WatchWindow);
    }
    if (recording) {
      recording.recorder.push({ input, config: changed });
      recording.held ||= step.hold !== null;
      recording.thrown ||= step.action === 'Fly';
      if (!recording.manual && !step.hold && !pointer.down) {
        if (!recording.held) recording = null;
        else if (!AIRBORNE.includes(step.action)) keepClip();
      }
    }
    return result;
  }

  function keepClip(): void {
    if (!recording) return;
    if (recording.manual || recording.thrown || !lastClip?.thrown) {
      lastClip = { ...recording.recorder.finish(), thrown: recording.thrown };
    }
    recording = null;
    replayControls();
  }

  function present(result: Rendered): void {
    renderer.draw(result);
    desktop.react(result.debug.inspection);
    const { step } = result;
    if (!replay && config.sound_enabled && step.sound_cue) audio.play(step.sound_cue);
    const focusBtn = $<HTMLButtonElement>('#focus-timer');
    if (result.focus_timer) {
      const min = Math.max(1, Math.ceil(result.focus_timer.remaining_ms / 60_000));
      focusBtn.textContent = t('focus.active').replace('{min}', String(min));
      focusBtn.setAttribute('aria-pressed', 'true');
    } else {
      focusBtn.textContent = t('focus.start');
      focusBtn.setAttribute('aria-pressed', 'false');
    }
    const grab = !replay && step.input_window_enabled && overPet();
    document.body.dataset.cursor = !replay && step.hold ? 'grabbing' : grab ? 'grab'
      : !replay && step.cursor_shape === 'Hand' ? 'pointer' : 'default';
    telemetry(result);
    clearTimeout(readoutTimer);
    readoutTimer = window.setTimeout(() => ($('#t-draws').textContent = String(renderer.drawsPerSecond(performance.now()))), 1050);
  }

  function telemetry({ step, debug }: Rendered): void {
    if (drawer.hidden) return;
    const now = replay ? replay.timeAt(replay.index) : clock.now();
    $('#t-action').textContent = debug.contact ? t(`pet.${debug.contact}`) : t(`action.${step.action}`);
    $('#t-mode').textContent = t(`mode.${step.mode}`);
    $('#t-interest').textContent = step.interest.toFixed(2);
    $<HTMLMeterElement>('#t-meter').value = step.interest;
    $('#t-zone').textContent = debug.grab_zone ? t(`zone.${debug.grab_zone}`) : '–';
    $('#t-stretch').textContent = `${(step.hold?.stretch ?? 1).toFixed(2)}x`;
    $('#t-loop').textContent = t(resting && !replay ? 'loop.rest' : 'loop.active');
    $('#t-draws').textContent = String(renderer.drawsPerSecond(performance.now()));
    $('#t-wake').textContent = step.next_wake_ms === null ? '–' : `+${Math.max(0, (step.next_wake_ms - now) / 1000).toFixed(2)} s`;
    $('#t-input').textContent = t(step.input_window_enabled ? 'input.interactive' : 'input.pass');
    $('#t-surfaces').textContent = String(debug.surfaces.length);
  }

  function tick(): void {
    raf = 0;
    clearTimeout(timer);
    if (document.hidden || replay) return;
    last = liveStep();
    const now = clock.now();
    const { position, next_wake_ms: next } = last.step;
    const ramp = now - pointer.movedAt < RAMP_MS
      && Math.hypot(pointer.x - position.x, pointer.y - (position.y - config.size_px / 2)) <= LURE_RADIUS;
    resting = !(pointer.down || ramp || windowsDirty || (next !== null && next <= now + 32));
    present(last);
    if (!resting) raf = requestAnimationFrame(tick);
    else if (next !== null) timer = window.setTimeout(tick, Math.min(next - now, 2 ** 31 - 1));
  }

  function wake(): void {
    if (document.hidden || replay || raf) return;
    clearTimeout(timer);
    raf = requestAnimationFrame(tick);
  }

  function flush(): void {
    cancelAnimationFrame(raf);
    tick();
  }

  function replayControls(): void {
    $<HTMLButtonElement>('#r-last').disabled = !lastClip;
    for (const id of ['#r-back', '#r-forward', '#r-live']) $<HTMLButtonElement>(id).disabled = !replay;
    $('#r-record').textContent = t(recording?.manual ? 'replay.stop' : 'replay.record');
    $<HTMLButtonElement>('#r-record').disabled = !!replay;
    $('#r-status').textContent = replay
      ? `${t('replay.frame')} ${replay.index + 1} / ${replay.length}`
      : t(recording?.manual ? 'replay.recording' : lastClip ? 'replay.ready' : 'replay.empty');
  }

  function showReplay(): void {
    present(replay!.current);
    replayControls();
  }

  function play(): void {
    replayRaf = 0;
    if (document.hidden || !replay || speed === 0) return;
    const now = clock.now();
    replayClock += (now - replayStamp) * speed;
    replayStamp = now;
    let next = replay.index;
    while (next + 1 < replay.length && replay.timeAt(next + 1) - replay.timeAt(0) <= replayClock) next++;
    if (next !== replay.index) {
      replay.seek(next);
      showReplay();
    }
    if (replay.index < replay.length - 1) replayRaf = requestAnimationFrame(play);
  }

  let replayStamp = 0;
  function resume(): void {
    cancelAnimationFrame(replayRaf);
    replayRaf = 0;
    if (document.hidden || !replay || speed === 0) return;
    replayClock = replay.timeAt(replay.index) - replay.timeAt(0);
    replayStamp = clock.now();
    replayRaf = requestAnimationFrame(play);
  }

  function leaveReplay(): void {
    if (!replay) return;
    cancelAnimationFrame(replayRaf);
    replay = null;
    replayControls();
    wake();
  }

  $('#r-last').addEventListener('click', () => {
    if (!lastClip) return;
    cancelAnimationFrame(raf);
    clearTimeout(timer);
    raf = 0;
    recording = null;
    replay = new ReplaySession(lastClip);
    if (speed === 0) speed = Number(($<HTMLSelectElement>('#r-speed').value = '1'));
    showReplay();
    resume();
  });
  $('#r-record').addEventListener('click', () => {
    if (recording?.manual) keepClip();
    else recording = { recorder: new Recorder(engine), manual: true, held: false, thrown: false };
    replayControls();
    flush();
  });
  $('#r-live').addEventListener('click', leaveReplay);
  for (const [id, delta] of [['#r-back', -1], ['#r-forward', 1]] as const) {
    $(id).addEventListener('click', () => {
      if (!replay) return;
      speed = 0;
      $<HTMLSelectElement>('#r-speed').value = '0';
      cancelAnimationFrame(replayRaf);
      replay.seek(replay.index + delta);
      showReplay();
    });
  }
  $<HTMLSelectElement>('#r-speed').addEventListener('change', (event) => {
    speed = Number((event.target as HTMLSelectElement).value);
    resume();
  });

  const onStage = (target: EventTarget | null) => !(target as Element).closest?.('#toolbar, #drawer, #hint, #menu, #pet-picker');
  const track = (event: PointerEvent | MouseEvent) => {
    pointer.x = event.clientX;
    pointer.y = event.clientY;
    pointer.shift = event.shiftKey;
    pointer.movedAt = clock.now();
  };

  document.addEventListener('pointermove', (event) => {
    if (picker.open) return;
    track(event);
    wake();
  }, true);
  document.addEventListener('pointerdown', (event) => {
    if (!menu.hidden && !menu.contains(event.target as Node)) menu.hidden = true;
    consumed = false;
    if (picker.open) return;
    track(event);
    if (replay || !onStage(event.target)) return;
    flush();
    consumed = last.step.input_window_enabled && overPet();
    if (event.button === 0) {
      pointer.down = true;
      events.push('PrimaryDown');
    } else if (event.button === 2) events.push('SecondaryDown');
    if (consumed) {
      event.preventDefault();
      event.stopPropagation();
      document.documentElement.setPointerCapture(event.pointerId);
    }
    flush();
  }, true);
  const release = (event: PointerEvent) => {
    if (event.button > 0 || !pointer.down) return;
    track(event);
    pointer.down = false;
    events.push('PrimaryUp');
    flush();
  };
  document.addEventListener('pointerup', release, true);
  document.addEventListener('pointercancel', () => {
    pointer.down = false;
    inputLost = true;
    wake();
  }, true);
  for (const type of ['mousedown', 'click', 'dblclick']) {
    document.addEventListener(type, (event) => {
      if (!consumed || (event as MouseEvent).detail === 0) return;
      event.preventDefault();
      event.stopPropagation();
    }, true);
  }
  document.addEventListener('contextmenu', (event) => {
    if (replay || !onStage(event.target)) return;
    track(event);
    flush();
    if (!last.step.input_window_enabled || !overPet()) return;
    event.preventDefault();
    const firstWatched = watched.values().next().value;
    $('#m-exclude').hidden = firstWatched === undefined;
    menu.dataset.window = String(firstWatched ?? '');
    menu.hidden = false;
    menu.style.left = `${Math.min(event.clientX, innerWidth - menu.offsetWidth - 8)}px`;
    menu.style.top = `${Math.min(event.clientY, innerHeight - menu.offsetHeight - 8)}px`;
    menu.querySelector('button')!.focus();
  });
  menu.addEventListener('click', (event) => {
    const command = (event.target as HTMLElement).closest('button')?.dataset.command;
    if (!command) return;
    if (command === 'hide') commands.push({ HideFor: HIDE_MS });
    else if (command === 'toy') tossToy = { x: pointer.x, y: pointer.y };
    else if (command === 'exclude') {
      const app = desktop.owner(Number(menu.dataset.window));
      config.excluded_apps.push(app);
      commands.push({ ExcludeApp: app });
      windowsDirty = true;
    } else commands.push(command as PetCommand);
    menu.hidden = true;
    wake();
  });

  const shift = (down: boolean) => {
    pointer.shift = down;
    $('#shift').classList.toggle('on', down);
    wake();
  };
  document.addEventListener('keydown', (event) => {
    if (picker.open) return;
    if (event.key === 'Escape') menu.hidden = true;
    if (event.key === 'Shift') {
      if (!event.repeat) shift(true);
      return;
    }
    events.push('KeyActivity');
    wake();
  }, true);
  document.addEventListener('keyup', (event) => {
    if (event.key === 'Shift') shift(false);
  }, true);
  window.addEventListener('blur', () => {
    inputLost ||= pointer.down;
    pointer.down = false;
    shift(false);
  });

  const relayout = () => {
    const area = display().work_area;
    renderer.resize(stage.clientWidth, stage.clientHeight);
    desktop.layout(area);
    drawer.style.top = `${area.y + 4}px`;
    displaysDirty = windowsDirty = true;
    if (replay && !document.hidden) showReplay();
    else wake();
  };
  window.addEventListener('resize', relayout);
  drawer.style.top = `${display().work_area.y + 4}px`;

  const reconfigure = () => {
    configDirty = true;
    wake();
  };
  const resizePet = (px: number) => {
    if (px === config.size_px) return;
    leaveReplay();
    const height = display().work_area.height;
    config.size_px = px;
    showSize(px);
    store('size', String(px));
    if (height !== display().work_area.height) displaysDirty = true;
    reconfigure();
  };
  size.addEventListener('input', () => resizePet(size.valueAsNumber));
  let wheel = 0;
  $('.size-control').addEventListener('wheel', (event) => {
    if (event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const delta = Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? -event.deltaY : event.deltaX;
    wheel += event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? delta / 25 : delta * 4 / 3;
    const change = Math.trunc(wheel);
    wheel -= change;
    resizePet(Math.max(PET_SIZE.min, Math.min(PET_SIZE.max, config.size_px + change)));
  }, { passive: false });
  reduced.addEventListener('change', () => {
    config.reduced_motion = reduced.matches;
    reconfigure();
  });

  toolbar.addEventListener('click', (event) => {
    const button = (event.target as HTMLElement).closest('button');
    if (!button) return;
    const { set } = button.dataset;
    if (set === 'lang') {
      lang = button.value as Lang;
      store('lang', lang);
      const height = toolbar.offsetHeight;
      translate();
      pickerHandle.refresh();
      if (height !== toolbar.offsetHeight) relayout();
      replayControls();
      if (last) telemetry(replay?.current ?? last);
    } else if (set === 'range') config.activity_range = button.value as PetConfig['activity_range'];
    else if (set === 'live') config.liveliness = button.value as PetConfig['liveliness'];
    else if (button.id === 'battery') config.on_battery = !config.on_battery;
    else if (button.id === 'sound') {
      config.sound_enabled = !config.sound_enabled;
      store('sound', config.sound_enabled ? '1' : '0');
    } else if (button.id === 'direct-grab') {
      config.direct_grab = !config.direct_grab;
      store('directGrab', config.direct_grab ? '1' : '0');
    } else if (button.id === 'summon') summon = true;
    else if (button.id === 'toss-toy') {
      const area = display().work_area;
      tossToy = { x: area.x + area.width * 0.5, y: area.y + area.height * 0.35 };
    } else if (button.id === 'focus-timer') {
      focusCommand = last?.focus_timer ? 'cancel' : { start: 25 * 60_000 };
    } else if (button.id === 'hide') hide = true;
    else if (button.id === 'debug') {
      drawer.hidden = !drawer.hidden;
      button.setAttribute('aria-expanded', String(!drawer.hidden));
      if (last) telemetry(replay?.current ?? last);
    }
    press();
    if (set === 'range' || set === 'live' || button.id === 'battery' || button.id === 'sound' || button.id === 'direct-grab') reconfigure();
    if (button.id === 'summon' || button.id === 'hide' || button.id === 'toss-toy' || button.id === 'focus-timer') {
      leaveReplay();
      wake();
    }
  });
  $<HTMLSelectElement>('#time').addEventListener('change', (event) => {
    hour = (event.target as HTMLSelectElement).value;
    wake();
  });

  $('#hint').hidden = stored('hint') === 'off';
  $('#hint button').addEventListener('click', () => {
    $('#hint').hidden = true;
    store('hint', 'off');
  });

  const packInput = $<HTMLInputElement>('#pack-input');
  const packClear = $<HTMLButtonElement>('#pack-clear');
  const packStatus = $('#pack-status');
  $('#pack-import').addEventListener('click', () => packInput.click());
  packClear.addEventListener('click', () => {
    renderer.setSpritePack(null);
    packClear.hidden = true;
    packStatus.textContent = t('pack.rights');
    wake();
  });
  packInput.addEventListener('change', async () => {
    const files = Array.from(packInput.files ?? []);
    packInput.value = '';
    if (files.length === 0) return;
    const entries = await Promise.all(
      files.map(async (file) => ({
        name: file.webkitRelativePath || file.name,
        header: file.name.toLowerCase().endsWith('.png')
          ? Array.from(new Uint8Array(await file.slice(0, 64).arrayBuffer()))
          : [],
      })),
    );
    const report = validateSpritePack(module, entries);
    if (!report.valid) {
      const reason = report.errors[0]
        ? `${report.errors[0].file}: ${report.errors[0].reason}`
        : `missing frames ${report.missing_required.join(', ')}`;
      packStatus.textContent = t('pack.invalid').replace('{reason}', reason);
      return;
    }
    const frames = new Map<number, ImageBitmap>();
    const prefix = report.prefix;
    for (const file of files) {
      const base = file.name.toLowerCase();
      if (!base.endsWith('.png') || !base.startsWith(prefix)) continue;
      const num = Number(base.slice(prefix.length, -4));
      if (!Number.isInteger(num) || num < 1 || num > 46 || frames.has(num)) continue;
      frames.set(num, await createImageBitmap(file));
    }
    renderer.setSpritePack(frames);
    packClear.hidden = false;
    packStatus.textContent = t('pack.loaded')
      .replace('{count}', String(frames.size))
      .replace('{ignored}', String(report.ignored_scripts));
    picker.close();
    wake();
  });

  const visibilityChanged = () => {
    clock.setHidden(document.hidden);
    if (document.hidden) {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(replayRaf);
      raf = replayRaf = 0;
      clearTimeout(timer);
      clearTimeout(readoutTimer);
      events = [];
      inputLost = true;
      consumed = pointer.down = false;
      pointer.movedAt = -RAMP_MS;
      shift(false);
    } else if (replay) {
      showReplay();
      if (speed && replay.index < replay.length - 1) replayRaf = requestAnimationFrame(play);
    } else {
      wake();
    }
  };
  document.addEventListener('visibilitychange', visibilityChanged);
  replayControls();
  if (document.hidden) visibilityChanged();
  else tick();
}

translate();
start().catch((error: unknown) => {
  console.error(error);
  const notice = $('#error');
  notice.hidden = false;
});
