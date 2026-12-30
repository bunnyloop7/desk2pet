import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const root = join(web, '..', '..');
const target = join(web, 'public', 'pet_ffi.wasm');

if (!(process.argv.includes('--if-missing') && existsSync(target))) {
  const result = spawnSync(
    'cargo',
    ['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'pet-ffi'],
    { cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_TARGET_DIR: join(root, 'target') } },
  );
  if (result.status !== 0) {
    console.error(result.error?.message ?? 'cargo build failed');
    process.exit(result.status ?? 1);
  }
  mkdirSync(dirname(target), { recursive: true });
  copyFileSync(join(root, 'target', 'wasm32-unknown-unknown', 'release', 'pet_ffi.wasm'), target);
}
