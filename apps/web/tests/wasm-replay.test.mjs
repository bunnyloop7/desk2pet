import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { PET_LOOKS, PET_SIZE, petSize } from '../src/types.ts';
import { MAX_FRAMES, Recorder, ReplaySession } from '../src/replay.ts';
import { loadModule, PetWasmClient, validateSpritePack } from '../src/wasm.ts';

const module = await loadModule(
  readFileSync(new URL('../../../target/wasm32-unknown-unknown/release/pet_ffi.wasm', import.meta.url)),
);
const SEED = 7n;
const config = { activity_range: 'normal', liveliness: 'normal', size_px: 120, excluded_apps: [], convention: 'mac_os' };
const displays = [{
  display_id: 'stage',
  frame: { x: 0, y: 0, width: 1200, height: 800 },
  work_area: { x: 0, y: 50, width: 1200, height: 702 },
  dock_rect: { x: 0, y: 752, width: 1200, height: 48 },
  scale_factor: 2,
  refresh_hz: 60,
  is_primary: true,
  notch_inset_top: 0,
}];
const window = {
  id: 1, owner_name: 'Notes', bounds: { x: 100, y: 350, width: 360, height: 240 }, z_order: 0,
  is_visible: true, is_minimized: false, is_maximized: false, is_transparent: false, alpha: 1,
  is_click_through: false, is_on_current_desktop: true, is_self: false, is_regular_app: true, is_cloaked: false,
};

function throwInputs() {
  const inputs = [];
  let now = 1000;
  const push = (cursor, extra = {}) => inputs.push({ now_ms: (now += 16), local_hour: 14, cursor, ...extra });
  push({ x: 20, y: 100 }, { windows: [window] });
  for (let i = 0; i < 20; i++) push({ x: 600 + (i % 8 < 4 ? 60 : -60), y: 690 });
  const held = { primary_down: true, shift_down: true };
  push({ x: 590, y: 680 }, { ...held, events: ['PrimaryDown'] });
  for (let i = 1; i <= 25; i++) push({ x: 590, y: 680 - i * 12 }, held);
  for (let i = 1; i <= 8; i++) push({ x: 590 + i * 30, y: 380 - i * 4 }, held);
  push({ x: 830, y: 348 }, { events: ['PrimaryUp'] });
  for (let i = 0; i < 90; i++) push({ x: 830, y: 348 });
  return inputs;
}

const essence = ({ step }) => [step.position, step.action, step.hold?.stretch ?? null];

test('pickup and throw produce valid output and a full visual frame', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const outputs = throwInputs().map((input) => engine.step(input));
  assert.ok(outputs.length >= 60);
  for (const { step, frame, debug } of outputs) {
    assert.ok(Number.isFinite(step.position.x) && Number.isFinite(step.position.y));
    assert.ok(frame.parts.length >= 14);
    assert.ok(Array.isArray(debug.surfaces));
  }
  const actions = new Set(outputs.map(({ step }) => step.action));
  assert.ok(outputs.some(({ step }) => step.hold), 'picked up');
  assert.ok(outputs.some(({ debug }) => debug.grab_zone), 'zone reported');
  assert.ok(actions.has('Fly'), `thrown, got ${[...actions]}`);
  engine.free();
  assert.throws(() => engine.step(throwInputs()[0]), /freed/);
});

test('reset with the same seed replays bit-identically', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const inputs = throwInputs();
  const first = inputs.map((input) => essence(engine.step(input)));
  engine.reset(SEED);
  const second = inputs.map((input) => essence(engine.step(input)));
  assert.deepStrictEqual(second, first);
  engine.free();
});

test('mid-session recording replays and steps backwards exactly', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const inputs = throwInputs();
  for (const input of inputs.slice(0, 21)) engine.step(input);
  const recorder = new Recorder(engine);
  const live = inputs.slice(21).map((input) => {
    recorder.push({ input });
    return essence(engine.step(input));
  });
  const replay = new ReplaySession(recorder.finish());
  assert.deepStrictEqual(live.map((_, i) => essence(replay.seek(i))), live);
  assert.deepStrictEqual(essence(replay.seek(10)), live[10]);
  assert.deepStrictEqual(essence(replay.seek(9)), live[9]);
});

test('the ring keeps the newest frames and stays exact', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const recorder = new Recorder(engine);
  const live = [];
  for (let i = 0; i < MAX_FRAMES + 50; i++) {
    const input = { now_ms: 1000 + i * 100, local_hour: 14, cursor: { x: 20, y: 100 } };
    const changed = i === 10 ? { ...config, liveliness: 'active' } : undefined;
    recorder.push({ input, config: changed });
    if (changed) engine.updateConfig(changed);
    live.push(essence(engine.step(input)));
  }
  const replay = new ReplaySession(recorder.finish());
  assert.equal(replay.length, MAX_FRAMES);
  assert.deepStrictEqual(live.slice(50).map((_, i) => essence(replay.seek(i))), live.slice(50));
});

test('a resting pet sleeps until its next wake', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const input = { now_ms: 1000, local_hour: 14, cursor: { x: 20, y: 100 } };
  engine.step(input);
  const { step } = engine.step({ ...input, now_ms: 1300 });
  assert.ok(step.next_wake_ms > 1300 + 100, `next wake ${step.next_wake_ms}`);
  engine.free();
});

test('repeated steps do not grow wasm memory', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const run = (from) => {
    for (let i = from; i < from + 500; i++) engine.step({ now_ms: i * 16, local_hour: 14, cursor: { x: 20, y: 100 } });
  };
  run(0);
  const size = engine.memoryBytes;
  run(500);
  run(1000);
  assert.equal(engine.memoryBytes, size);
  engine.free();
});

test('all pet portraits are distinct, persistent on reset and replayable through changes', () => {
  const input = { now_ms: 1000, local_hour: 12, cursor: { x: -1000, y: -1000 }, commands: ['Sit'] };
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const original = engine.step(input).frame;
  const portraits = PET_LOOKS.map((look) => {
    const settings = { ...config, look };
    engine.updateConfig(settings);
    engine.reset(SEED);
    const portrait = engine.step(input).frame;
    const other = PetWasmClient.create(module, SEED, settings, displays);
    assert.deepEqual(other.step(input).frame, portrait);
    other.free();
    return JSON.stringify(portrait.parts);
  });
  assert.equal(new Set(portraits).size, PET_LOOKS.length);
  assert.equal(portraits[0], JSON.stringify(original.parts));
  assert.throws(() => engine.updateConfig({ ...config, look: 'missing' }), /config rejected/);
  engine.reset(SEED);
  assert.equal(JSON.stringify(engine.step(input).frame.parts), portraits.at(-1));

  const recorder = new Recorder(engine);
  const frames = PET_LOOKS.map((look, i) => {
    const next = { ...input, now_ms: 1200 + 200 * i };
    const settings = { ...config, look };
    engine.updateConfig(settings);
    recorder.push({ input: next, config: settings });
    return engine.step(next).frame;
  });
  const replay = new ReplaySession(recorder.finish());
  for (const index of [PET_LOOKS.length - 1, 9, 4, 0, 1, 2, 10, 14, 17]) {
    assert.deepEqual(replay.seek(index).frame, frames[index]);
  }
  engine.free();
});

test('size restores a saved whole pixel value or the smaller default', () => {
  assert.deepEqual(PET_SIZE, { min: 64, max: 320, initial: 85 });
  for (const value of [null, '', '63', '321', 'foo', '165.6']) assert.equal(petSize(value), 85);
  for (let px = 64; px <= 320; px++) assert.equal(petSize(String(px)), px);
});

test('slider changes keep the floor and replay in sync', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const cursor = { x: 30, y: 100 };
  const initial = engine.step({ now_ms: 1000, local_hour: 14, cursor });
  const recorder = new Recorder(engine);
  const frames = [64, 85, 96, 121, 128, 160, 240, 320].map((size_px, i) => {
    const next = { ...config, size_px };
    const input = { now_ms: 1200 + 200 * i, local_hour: 14, cursor };
    engine.updateConfig(next);
    recorder.push({ input, config: next });
    const result = engine.step(input);
    assert.equal(result.frame.size_px, size_px);
    assert.deepEqual(result.step.position, initial.step.position);
    const b = result.frame.bounding_box;
    assert.ok(b.width > size_px * 0.5 && b.width <= size_px);
    assert.ok(b.height > size_px * 0.5 && b.height <= size_px);
    return result.frame;
  });
  const replay = new ReplaySession(recorder.finish());
  for (const i of [7, 0, 3, 1, 4, 2, 5, 6]) assert.deepEqual(replay.seek(i).frame, frames[i]);
  engine.free();
});

test('shrinking a pet shrinks its interactive area without losing the four grips', () => {
  const controls = { local_hour: 14, shift_down: true };
  for (const [dx, dy, grip] of [[14, 14, 'HoldScruff'], [14, 48, 'HoldArmpits'],
    [-4, 45, 'HoldBelly'], [-4, 24, 'HoldBottom']]) {
    const engine = PetWasmClient.create(module, SEED, config, displays);
    const { step: { position: p } } = engine.step({ now_ms: 1000, cursor: { x: 0, y: 0 }, ...controls });
    engine.updateConfig({ ...config, size_px: 64 });
    const outside = { x: p.x + 36, y: p.y - 32 };
    const cursor = { x: p.x + dx, y: p.y - 64 + dy };
    const probe = (now_ms, cursor, extra = {}) => engine.step({ ...controls, now_ms, cursor, ...extra }).step;
    assert.equal(probe(1100, outside).input_window_enabled, false);
    assert.equal(probe(1200, cursor).input_window_enabled, true);
    probe(1216, cursor, { primary_down: true, events: ['PrimaryDown'] });
    const lifted = { x: cursor.x, y: cursor.y - 60 };
    probe(1250, lifted, { primary_down: true });
    const result = probe(1500, lifted, { primary_down: true });
    assert.equal(result.action, grip);
    assert.ok(result.hold);
    engine.free();
  }
});

test('a shelf inside a window gets a landing and a timed response at the indicated icon', () => {
  for (const look of ['ink', 'corgi', 'lop']) {
    const pet = PetWasmClient.create(module, SEED, { ...config, look }, displays);
    const cursor = { x: 250, y: 506 };
    const pointed_box = { x: 150, y: 470, width: 260, height: 80 };
    let refresh = false;
    const reactions = [];
    for (let now_ms = 0; now_ms < 3900; now_ms += 16) {
      const { step, debug } = pet.step({ now_ms, local_hour: 14, cursor, pointed_box,
        ...(refresh ? { windows: [window] } : {}) });
      refresh = step.requests.includes('QueryWindowList');
      if (debug.inspection) {
        assert.deepEqual(debug.inspection[0], cursor);
        assert.equal(step.position.y, pointed_box.y);
        reactions.push(debug.inspection[1]);
      }
    }
    assert.ok(reactions.includes(0.5) && reactions.at(-1) > 0.98);
    pet.free();
  }
});

test('a deliberate stroke renders once and replays with identical expressions', () => {
  for (const look of PET_LOOKS) {
    const engine = PetWasmClient.create(module, SEED, { ...config, look }, displays);
    const { step: { position } } = engine.step({
      now_ms: 1000, local_hour: 12, cursor: { x: 0, y: 0 }, commands: ['Sit'],
    });
    const recorder = new Recorder(engine);
    const sample = (now_ms, dx) => {
      const input = { now_ms, local_hour: 12, cursor: { x: position.x + dx, y: position.y - 60 } };
      recorder.push({ input });
      return engine.step(input);
    };
    sample(2400, 0);
    sample(2820, 0);
    sample(2900, 26);
    sample(3000, 0);
    const response = sample(3330, 0);
    assert.ok(response.step.overlay.blink_amount > 0.8, look);
    const rest = sample(3900, 0);
    assert.equal(rest.step.overlay.active, false);
    assert.notDeepEqual(response.frame.parts, rest.frame.parts);
    const replay = new ReplaySession(recorder.finish());
    assert.deepEqual(replay.seek(4).frame, response.frame);
    engine.free();
  }
});

test('companions replay in paint order and config updates preserve the primary pet', () => {
  const engine = PetWasmClient.create(module, SEED, config, displays);
  const input = { now_ms: 1000, local_hour: 14, cursor: { x: 600, y: 680 } };
  assert.equal(engine.step(input).others, undefined);
  const recorder = new Recorder(engine);
  const added = { ...config, friends: ['corgi', 'lop', 'beagle', 'calico'] };
  const events = [
    { input: { ...input, now_ms: 1100, together: 'Look' }, config: added },
    { input: { ...input, now_ms: 3400 } },
    { input: { ...input, now_ms: 3900, cursor: { x: 816, y: 690 } } },
    { input: { ...input, now_ms: 4800, together: 'Sleep' } },
    { input: { ...input, now_ms: 7400 } },
    { input: { ...input, now_ms: 8400 }, config },
  ];
  const live = events.map((event) => {
    recorder.push(event);
    if (event.config) engine.updateConfig(event.config);
    return engine.step(event.input);
  });
  assert.equal(live[2].focus, 4);
  assert.equal(live[2].others.length, 4);
  assert.equal(live[2].step.action, 'LookAt');
  assert.ok(live[4].others.every(({ step }) => step.asleep));
  assert.equal(live[5].others, undefined);
  const replay = new ReplaySession(recorder.finish());
  for (const i of [0, 2, 4, 1, 5]) assert.deepEqual(replay.seek(i), live[i]);
  assert.throws(() => engine.updateConfig({ ...config, friends: PET_LOOKS }));
  engine.free();
});

test('pointing at edges animates the pet without changing a mock window', () => {
  for (const [x, y, contact] of [[250, 585, 'traverse'], [455, 490, 'push']]) {
    const engine = PetWasmClient.create(module, SEED, config, displays);
    const input = { local_hour: 14, cursor: { x, y }, active_window: window.bounds, shift_down: true };
    engine.step({ ...input, now_ms: 1000 });
    engine.step({ ...input, now_ms: 1620 });
    const jump = engine.step({ ...input, now_ms: 1640, windows: [window] });
    assert.deepEqual(jump.step.requests, [{ WatchWindow: 1 }]);
    const start = engine.step({ ...input, now_ms: 2440 });
    const a = engine.step({ ...input, now_ms: 2800 });
    const b = engine.step({ ...input, now_ms: 3200 });
    assert.equal(start.debug.contact, contact);
    assert.equal(a.debug.contact, contact);
    assert.notDeepEqual(a.frame.parts, b.frame.parts);
    assert.equal(a.step.position.x === b.step.position.x, contact === 'push');
    assert.deepEqual(b.step.requests, []);
    engine.free();
  }
});

test('growing the seated trio keeps all three accessible in the live view and replay', () => {
  const trio = { ...config, size_px: 85, friends: ['corgi', 'snow'] };
  const engine = PetWasmClient.create(module, SEED, trio, displays);
  const input = { now_ms: 1000, local_hour: 14, cursor: { x: 20, y: 100 } };
  engine.step({ ...input, together: 'Sit' });
  engine.step({ ...input, now_ms: 3400 });
  const recorder = new Recorder(engine);
  const large = { ...trio, size_px: 320 };
  engine.updateConfig(large);
  const results = [312, 600, 888].map((x, i) => {
    const sample = { ...input, now_ms: 3500 + i * 16, cursor: { x, y: 600 }, shift_down: true };
    recorder.push({ input: sample, config: i === 0 ? large : undefined });
    const result = engine.step(sample);
    assert.equal(result.focus, i);
    assert.equal(result.step.position.x, x);
    return result;
  });
  const replay = new ReplaySession(recorder.finish());
  for (const i of [2, 0, 1]) assert.deepEqual(replay.seek(i), results[i]);
  engine.free();
});

test('eight duplicate pets, middle dismissal, and follow train work through wasm', () => {
  const squad = {
    ...config,
    look: 'capybara',
    friends: ['capybara', 'capybara', 'panda', 'panda', 'red_fox', 'fennec', 'golden'],
    direct_grab: true,
  };
  const engine = PetWasmClient.create(module, SEED, squad, displays);
  const input = { now_ms: 1000, local_hour: 14, cursor: { x: 20, y: 100 } };
  const first = engine.step(input);
  assert.equal(first.others.length, 7);
  // Remove middle companion without dropping others.
  const trimmed = { ...squad, friends: ['capybara', 'panda', 'panda', 'red_fox', 'fennec', 'golden'] };
  engine.updateConfig(trimmed);
  const train = engine.step({ ...input, now_ms: 1100, together: 'FollowTrain' });
  assert.equal(train.others.length, 6);
  // 8 friends (9 total) must still be rejected.
  assert.throws(() => engine.updateConfig({
    ...squad,
    friends: [...squad.friends, 'polar'],
  }), /config rejected/);
  engine.free();
});

test('focus timer and tossed toy run and settle cleanly through wasm', () => {
  const engine = PetWasmClient.create(module, 99n, { ...config, sound_enabled: true }, displays);
  const started = engine.step({
    now_ms: 1000,
    local_hour: 14,
    cursor: { x: 400, y: 400 },
    focus_command: { start: 5000 },
    toss_toy: { x: 350, y: 350 },
  });
  assert.ok(started.focus_timer);
  assert.equal(started.focus_timer.remaining_ms, 5000);
  assert.ok(started.toy);
  const done = engine.step({
    now_ms: 6100,
    local_hour: 14,
    cursor: { x: 400, y: 400 },
  });
  assert.equal(done.focus_timer, undefined);
  assert.equal(done.step.sound_cue, 'focus_done');
  const expired = engine.step({
    now_ms: 15000,
    local_hour: 14,
    cursor: { x: 400, y: 400 },
  });
  assert.equal(expired.toy, undefined);
  engine.free();
});

test('sprite pack preflight validation blocks scripts and checks headers through wasm', () => {
  const valid1x1 = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
    0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
  ];
  const ok = validateSpritePack(module, [
    { name: 'shime1.png', header: valid1x1 },
    { name: 'shime2.png', header: valid1x1 },
    { name: 'shime3.png', header: valid1x1 },
    { name: 'shime5.png', header: valid1x1 },
    { name: 'shime11.png', header: valid1x1 },
    { name: 'Shimeji-ee.jar', header: [] },
    { name: 'actions.xml', header: [] },
  ]);
  assert.equal(ok.valid, true);
  assert.equal(ok.frame_count, 5);
  assert.equal(ok.ignored_scripts, 2);

  const broken = validateSpritePack(module, [
    { name: 'shime1.png', header: [1, 2, 3, 4] },
  ]);
  assert.equal(broken.valid, false);
  assert.ok(broken.errors.length > 0);
});
