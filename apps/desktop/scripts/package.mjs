import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { strict as assert } from 'node:assert'

const root = fileURLToPath(new URL('../../../', import.meta.url))
const args = process.argv.slice(2)
const mac = process.platform === 'darwin'
const cross = mac && args[0] === '--windows'
const universal = mac && args[0] === '--universal'
if ((!mac && process.platform !== 'win32') || args.length > Number(cross || universal)) {
  throw new Error('Usage: node apps/desktop/scripts/package.mjs [--universal | --windows (macOS host only)]')
}

function run(command, args, cwd = root) {
  return execFileSync(command, args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] })
}

const host = run('rustc', ['-vV']).match(/^host: (.+)$/m)[1].trim()
const windows = cross || !mac
const targets = universal ? ['aarch64-apple-darwin', 'x86_64-apple-darwin'] :
  [cross ? 'x86_64-pc-windows-gnu' : host]
const metadata = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', targets[0]]))
const desktop = metadata.packages.find(p => p.name === 'pet-desktop')
const output = join(metadata.target_directory, 'packages')
const version = desktop.version
const platform = universal ? 'universal-apple-darwin' : targets[0]
const archive = join(output, `desk2pet-${version}-${platform}.zip`)

function notices() {
  const seen = new Set()
  const texts = []
  function visit(id) {
    if (seen.has(id)) return
    seen.add(id)
    const pkg = metadata.packages.find(p => p.id === id)
    const node = metadata.resolve.nodes.find(n => n.id === id)
    if (pkg.source) {
      const dir = dirname(pkg.manifest_path)
      const files = readdirSync(dir).filter(f => /^(license(-mit|-unicode)?|notice)(\.txt)?$/i.test(f))
      assert(pkg.license.includes('MIT') && files.length, `Review license for ${pkg.name}`)
      texts.push([`${pkg.name} ${pkg.version}`, ...files.map(f => readFileSync(join(dir, f), 'utf8'))].join('\n'))
    }
    node.dependencies.forEach(visit)
  }
  visit(desktop.id)
  return texts.join('\n\n')
}

function build(target) {
  run('cargo', ['build', '--locked', '--release', '-p', 'pet-desktop', '--bin', 'pet-desktop',
    '--target', target, ...(windows ? ['--features', 'desktop-bundle'] : [])])
  return join(metadata.target_directory, target, 'release', windows ? 'pet-desktop.exe' : 'pet-desktop')
}

function bundleMac(dir, binaries) {
  const contents = join(dir, 'Contents')
  const exe = join(contents, 'MacOS', 'desk2pet')
  mkdirSync(dirname(exe), { recursive: true })
  if (universal) run('lipo', ['-create', ...binaries, '-output', exe])
  else copyFileSync(binaries[0], exe)
  const plist = join(contents, 'Info.plist')
  const info = {
    CFBundleExecutable: 'desk2pet',
    CFBundleIdentifier: 'com.desk2pet.app',
    CFBundleName: 'desk2pet',
    CFBundlePackageType: 'APPL',
    CFBundleShortVersionString: version,
    CFBundleVersion: version,
    LSUIElement: true,
    NSHighResolutionCapable: true,
  }
  writeFileSync(plist, JSON.stringify(info))
  run('plutil', ['-convert', 'xml1', plist])
  run('plutil', ['-lint', plist])
  for (const target of targets) {
    run('lipo', [exe, '-verify_arch', target.startsWith('aarch64') ? 'arm64' : 'x86_64'])
  }
  run('codesign', ['--force', '--sign', '-', dir])
}

function verify(dir) {
  const exe = windows ? join(dir, 'desk2pet.exe') : join(dir, 'Contents', 'MacOS', 'desk2pet')
  const resources = windows ? dir : join(dir, 'Contents', 'Resources')
  for (const file of ['LICENSE', 'THIRD_PARTY_NOTICES.txt']) assert(readFileSync(join(resources, file)).length)
  if (windows) {
    const pe = readFileSync(exe)
    assert.equal(pe.toString('ascii', 0, 2), 'MZ')
    const offset = pe.readUInt32LE(60)
    assert.equal(pe.readUInt32LE(offset), 0x4550)
    assert.equal(pe.readUInt16LE(offset + 24 + 68), 2, 'expected GUI subsystem')
  } else {
    run('codesign', ['--verify', '--strict', dir])
    assert.equal(run(exe, ['--version']).trim(), `pet-desktop ${version}`)
  }
  if (!cross) run(exe, ['--smoke-mock'])
}

const stage = mkdtempSync(join(tmpdir(), 'desk2pet-package-'))
try {
  const binaries = targets.map(build)
  const name = windows ? 'desk2pet' : 'desk2pet.app'
  const dir = join(stage, name)
  const resources = windows ? dir : join(dir, 'Contents', 'Resources')
  mkdirSync(resources, { recursive: true })
  copyFileSync(resolve(root, 'LICENSE'), join(resources, 'LICENSE'))
  writeFileSync(join(resources, 'THIRD_PARTY_NOTICES.txt'), notices())
  if (windows) copyFileSync(binaries[0], join(dir, 'desk2pet.exe'))
  else bundleMac(dir, binaries)
  const zip = join(stage, 'package.zip')
  const check = join(stage, 'verify')
  mkdirSync(check)
  if (windows) {
    run('tar', ['-a', '-cf', 'package.zip', name], stage)
    run('tar', ['-xf', 'package.zip', '-C', 'verify'], stage)
  } else {
    run('ditto', ['-c', '-k', '--norsrc', '--keepParent', dir, zip])
    run('ditto', ['-x', '-k', zip, check])
  }
  verify(join(check, name))
  mkdirSync(output, { recursive: true })
  copyFileSync(zip, archive)
  console.log(archive)
} finally {
  rmSync(stage, { recursive: true, force: true })
}
