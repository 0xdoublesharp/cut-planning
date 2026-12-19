// Build only into the staging directory. Never publish an unbuilt source tree.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const source = fileURLToPath(new URL('.', import.meta.url));
const root = join(source, '..');
const read = path => readFileSync(join(source, path), 'utf8');
const json = path => JSON.parse(read(path));
const writeJSON = (file, data) => writeFileSync(file, JSON.stringify(data, null, 2) + '\n');
const { CARGO_TARGET_DIR: target, CUT_PLANNING_DIST: dist, PROFILE: profile = 'release' } = process.env;
const [mode = 'all', triple] = process.argv.slice(2);
assert(['all', 'native', 'wasm'].includes(mode) && (!triple || mode === 'native'),
  'Usage: node build.mjs [native [target] | wasm]');
assert(['debug', 'release'].includes(profile), 'PROFILE must be debug or release');
assert(isAbsolute(target ?? '') && isAbsolute(dist ?? ''), 'Set absolute CARGO_TARGET_DIR and CUT_PLANNING_DIST');

const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--locked', '--format-version=1'], {cwd: root}));
const version = metadata.packages.find(p => p.name === 'cut-planning').version;
assert.equal(metadata.packages.find(p => p.name === 'cut-planning-js').version, version);
const declarations = read('index.d.ts').replace("'@0xdoublesharp/bin-packing'", "'./packing.js'");
const all = [...declarations.matchAll(/^export (?:declare )?function (\w+)\(/gm)].map(match => match[1]);
const reexportedTypes = [...declarations.matchAll(/^export type \{([^}]+)\}/gm)]
  .flatMap(match => match[1].split(',').map(name => name.trim()).filter(Boolean));
const publicTypes = [
  ...new Set([
    ...reexportedTypes,
    ...[...declarations.matchAll(/^export (?:type|interface) (\w+)/gm)].map(match => match[1]),
  ]),
];
const bars = ['plan1dCuts', 'plan1d_cuts'];
const sheets = ['plan2dCuts', 'plan2d_cuts', 'plan2dSawCuts', 'evaluateSawLayouts', 'planContours', 'planRoute'];
const variants = [
  ['', [], all],
  ['one-d', ['one-d'], bars],
  ['two-d', ['two-d', 'optimize'], all.filter(name => !bars.includes(name) && !name.includes('Irregular'))],
  ['planning', ['one-d', 'two-d'], [...bars, ...sheets]],
];

function build(triple, features = []) {
  const args = ['build', '--locked', '-p', 'cut-planning-js', '--target', triple];
  if (profile === 'release') args.push('--release');
  if (features.length) args.push('--no-default-features', '--features', features.join(','));
  execFileSync('cargo', args, { cwd: root, stdio: 'inherit' });
  return join(target, triple, profile);
}

function stage(project) {
  const out = join(dist, project);
  const {scripts, ...manifest} = json(project + '/package.json');
  assert.equal(manifest.version, version);
  mkdirSync(out, {recursive:true});
  writeJSON(join(out, 'package.json'), manifest);
  copyFileSync(join(root, 'LICENSE'), join(out, 'LICENSE'));
  copyFileSync(join(source, project, 'README.md'), join(out, 'README.md'));
  // Types only. Neither package requires a second solver at runtime.
  copyFileSync(join(root, '../bin-packing/bindings/node/wrapper.d.ts'), join(out, 'packing.d.ts'));
  writeFileSync(join(out, 'index.d.ts'), declarations);
  return {out, manifest};
}

function wrapper(entry, names, esm = false) {
  const api = read('api.js') + (names.includes('renderSawGuide') ? read('guide.js') : '');
  const bridge = names.includes('startCnc') ? 'planJson, SheetCursor' : 'planJson';
  const load = esm ? `import { ${bridge} } from '${entry}';` : `const { ${bridge} } = require('${entry}');`;
  // Explicit property assignments also support named ESM imports from CommonJS.
  const expose = esm
    ? `export const { ${names.join(', ')} } = createPlanner(${bridge});`
    : [`const planner = createPlanner(${bridge});`, ...names.map(name => `exports.${name} = planner.${name};`)].join('\n');
  return [load, api, expose, ''].join('\n');
}

function native() {
  const targets = json('node/targets.json');
  const host = triple ?? execFileSync('rustc', ['-vV'], {cwd: root, encoding:'utf8'}).match(/^host: (\S+)/m)[1];
  const key = Object.keys(targets).find(k => targets[k] === host);
  assert(key, 'Unsupported native target ' + host);
  const [os, cpu] = key.split('-');
  const {out, manifest} = stage('node');
  const {name, repository, homepage, bugs, keywords, engines, license, publishConfig} = manifest;
  assert.deepEqual(manifest.optionalDependencies,
    Object.fromEntries(Object.keys(targets).map(k => [name + '-' + k, version])));
  const platform = name + '-' + key;
  const system = {darwin:'macOS', linux:'Linux (glibc)', win32:'Windows'}[os];
  const targetName = system + ' ' + cpu;
  const dir = join(dist, 'node_modules', platform);
  const library = {darwin:'libcut_planning_js.dylib',linux:'libcut_planning_js.so',win32:'cut_planning_js.dll'}[os];
  const binary = join(build(host), library);
  mkdirSync(dir, {recursive:true});
  copyFileSync(binary, join(dir, 'cut-planning.node'));
  copyFileSync(join(out, 'LICENSE'), join(dir, 'LICENSE'));
  writeJSON(join(dir, 'package.json'), {
    name:platform, version, repository, homepage, bugs, license, engines, publishConfig,
    description:`Native Node.js binary for Cut Planning on ${targetName}. Plan saw cuts and CNC routes.`,
    keywords:[...keywords, os, cpu],
    main:'cut-planning.node', files:['cut-planning.node', 'LICENSE', 'README.md'],
    os:[os], cpu:[cpu], ...(os === 'linux' ? {libc:['glibc']} : {}),
  });
  writeFileSync(join(dir, 'README.md'), `# Cut Planning for ${targetName}

This package contains the native Node.js binary for saw scheduling, offcut
reuse, and CNC routing on ${targetName}.

Install [${name}](https://www.npmjs.com/package/${name}) with optional
dependencies enabled. npm selects this binary automatically on matching systems.

\`\`\`sh
npm install ${name}${version.includes('-rc.') ? '@next' : ''}
\`\`\`

The main package includes the JavaScript API and TypeScript declarations.
See the [examples](${homepage}) or [report an issue](${bugs.url}).
`);
  for (const file of ['load.cjs', 'targets.json']) copyFileSync(join(source,'node',file), join(out,file));
  writeFileSync(join(out, 'index.cjs'), wrapper('./load.cjs', all));
}

function wasm() {
  const {out} = stage('wasm');
  for (const [variant, features, names] of variants) {
    const binary = join(build('wasm32-unknown-unknown', features), 'cut_planning_js.wasm');
    const dir = join(out, variant);
    const types = variant ? '../index.js' : './index.js';
    for (const flavor of ['web', 'nodejs', 'bundler']) {
      const esm = flavor !== 'nodejs';
      const engine = join(dir, flavor);
      mkdirSync(engine, {recursive:true});
      execFileSync(process.env.WASM_BINDGEN || 'wasm-bindgen',
        ['--target',flavor,'--out-dir',engine,'--out-name','planner',binary], {stdio:'inherit'});
      // The generated cursor includes Symbol.dispose even when the caller
      // targets ES2022 and only imports the default web initializer.
      const typings = join(engine, 'planner.d.ts');
      const generated = readFileSync(typings, 'utf8');
      if (generated.includes('[Symbol.dispose]')) {
        writeFileSync(typings, '/// <reference lib="esnext.disposable" />\n' + generated);
      }
      writeJSON(join(engine,'package.json'), {type:esm ? 'module' : 'commonjs'});
      const entry = './' + flavor + '/planner.js';
      const init = flavor === 'web' ? `export { default } from '${entry}';\n` : '';
      const suffix = esm ? '.mjs' : '.cjs';
      writeFileSync(join(dir, flavor + suffix), init + wrapper(entry, names, esm));
      const api = variant
        ? `export type { ${publicTypes.join(', ')} } from '${types}';\nexport { ${names.join(', ')} } from '${types}';\n`
        : `export * from '${types}';\n`;
      writeFileSync(join(dir, flavor + (esm ? '.d.mts' : '.d.cts')), init + api);
    }
  }
}

if (mode !== 'wasm') native();
if (mode !== 'native') wasm();
