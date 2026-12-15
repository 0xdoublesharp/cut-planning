// Verify what a consumer receives, without resolving imports from this checkout.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const mode = process.argv[2] ?? 'all';
assert(['native','all'].includes(mode));
const dist = resolve(process.env.CUT_PLANNING_DIST);
const here = dirname(fileURLToPath(import.meta.url));
const consumer = mkdtempSync(join(tmpdir(), 'planner-consumer-'));
const archiveDir = process.env.ARTIFACT_DIR || consumer;
const npm = process.env.npm_execpath ? [process.execPath, process.env.npm_execpath]
  : process.platform === 'win32' ? [process.execPath, join(dirname(process.execPath),'node_modules/npm/bin/npm-cli.js')] : ['npm'];
const run = ([cmd, ...args], cwd = consumer) =>
  execFileSync(cmd, args, { cwd, encoding:'utf8', env:{...process.env, npm_config_cache:join(consumer,'cache')} });
const manifest = dir => JSON.parse(readFileSync(join(dir,'package.json'),'utf8'));

function pack(dir) {
  const [info] = Object.values(JSON.parse(run([...npm, 'pack', '--ignore-scripts', '--offline', '--json', '--pack-destination', archiveDir], dir)));
  const paths = info.files.map(f => f.path);
  assert(paths.includes('LICENSE') && paths.includes('README.md'), info.name);
  const platform = info.name.includes('cut-planning-') && !info.name.endsWith('-wasm');
  assert.equal(paths.filter(p => p.endsWith('.node')).length, platform ? 1 : 0);
  assert.equal(paths.filter(p => p.endsWith('.wasm')).length, info.name.endsWith('-wasm') ? 12 : 0);
  console.log('Packed', info.id, info.size, 'bytes');
  return join(archiveDir, info.filename);
}

try {
  mkdirSync(archiveDir, {recursive:true});
  const wrapper = join(dist,'node');
  const pkg = manifest(wrapper);
  assert.equal(Object.keys(pkg.optionalDependencies).length, 6);
  const platform = Object.keys(pkg.optionalDependencies).find(name =>
    name.startsWith(pkg.name + '-' + process.platform + '-' + process.arch));
  const binary = join(dist,'node_modules',platform);
  assert.equal(manifest(binary).name, platform);
  assert.equal(manifest(binary).version, pkg.version);
  for (const key of ['homepage','bugs','repository','license','engines']) {
    assert.deepEqual(manifest(binary)[key], pkg[key], key);
  }
  assert(manifest(binary).keywords.includes(process.arch));
  assert(manifest(binary).keywords.includes(process.platform));
  const packages = [pack(wrapper), pack(binary)];
  if (mode === 'all') packages.push(pack(join(dist,'wasm')));
  writeFileSync(join(consumer,'package.json'), '{"private":true}');
  run([...npm, 'install', '--ignore-scripts', '--offline', '--no-audit', '--no-fund', ...packages]);
  const installed = join(consumer, 'node_modules');
  const readme = name => readFileSync(join(installed, name, 'README.md'), 'utf8');
  assert(readme(platform).split(/\r?\n/).includes('npm install ' + pkg.name + (pkg.version.includes('-rc.') ? '@next' : '')));
  const examples = [...readme(pkg.name).matchAll(/```js\r?\n([\s\S]*?)\r?\n```/g)];
  for (const [,code] of examples) run([process.execPath, '--input-type=commonjs', '-e', code]);
  assert.match(readFileSync(join(consumer,'cuts.html'),'utf8'), /Pass 3 of 3/);
  copyFileSync(join(here,'packed.mjs'), join(consumer,'packed.mjs'));
  if (mode === 'all') {
    if (process.env.WEBPACK_PATH) {
      copyFileSync(resolve(here, '../../../bin-packing/bindings/test/bundle.mjs'), join(consumer, 'bundle.mjs'));
    }
    copyFileSync(join(here,'consumer.mts'), join(consumer,'consumer.mts'));
    const tsc = process.env.TSC_PATH ? [process.execPath,process.env.TSC_PATH] : ['tsc'];
    execFileSync(tsc[0], [...tsc.slice(1),'--strict','--lib','es2022,dom','--target','es2022','--module','nodenext','consumer.mts'],
      {cwd:consumer, stdio:'inherit'});
  }
  execFileSync(process.execPath, ['--experimental-wasm-modules','packed.mjs',mode], {cwd:consumer, stdio:'inherit'});
} finally {
  rmSync(consumer, {recursive:true,force:true});
}
