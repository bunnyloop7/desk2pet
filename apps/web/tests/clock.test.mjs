import assert from 'node:assert/strict';
import { test } from 'node:test';
import { PlaygroundClock } from '../src/clock.ts';

test('hidden time does not advance a live wake deadline or a replay frame', () => {
  const clock = new PlaygroundClock();
  const start = clock.now(500);
  clock.setHidden(true, 520);
  clock.setHidden(true, 540);
  assert.equal(clock.now(2600) - start, 20);
  clock.setHidden(false, 2720);
  clock.setHidden(false, 2750);
  assert.equal(clock.now(2770) - start, 70);
  clock.setHidden(true, 2800);
  clock.setHidden(false, 9900);
  assert.equal(clock.now(9920) - start, 120);
});

test('the playground can start in a background tab', () => {
  const clock = new PlaygroundClock();
  clock.setHidden(true, 0);
  assert.equal(clock.now(300), 0);
  clock.setHidden(false, 8000);
  assert.equal(clock.now(8016), 16);
});
