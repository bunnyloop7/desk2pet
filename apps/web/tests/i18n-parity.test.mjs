import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { PET_LOOKS } from '../src/types.ts';
import { dictionaries } from '../src/i18n.ts';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');

test('ko and en have identical non-empty keys', () => {
  assert.deepEqual(Object.keys(dictionaries.ko).sort(), Object.keys(dictionaries.en).sort());
  for (const [lang, entries] of Object.entries(dictionaries)) {
    for (const [key, value] of Object.entries(entries)) {
      assert.ok(value.trim(), `${lang}.${key} is empty`);
      assert.doesNotMatch(value, /\b(TODO|TBD)\b/i, `${lang}.${key}`);
    }
  }
});

test('source duplicates no dictionary key', () => {
  const source = read('../src/i18n.ts');
  const keys = [...source.matchAll(/^ {2}'([\w.]+)':/gm)].map((match) => match[1]);
  assert.equal(keys.length, Object.keys(dictionaries.ko).length * 2);
});

test('every referenced key exists', () => {
  const sources = ['../index.html', '../src/main.ts', '../src/desktop.ts'].map(read).join('\n');
  const used = [
    ...sources.matchAll(/data-i18n(?:-label|-placeholder)?="([\w.]+)"/g),
    ...sources.matchAll(/\bt\('([\w.]+)'/g),
  ].map((match) => match[1]);
  assert.ok(used.length > 40);
  for (const key of used) assert.ok(key in dictionaries.en, key);
});

test('each pet has a distinct name in every language', () => {
  for (const entries of Object.values(dictionaries)) {
    const labels = PET_LOOKS.map((look) => entries[`pet.${look}`]);
    assert.ok(labels.every(Boolean));
    assert.equal(new Set(labels).size, PET_LOOKS.length);
  }
});
