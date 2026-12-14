// The source check runs on every change. Tags additionally require all eight tested tarballs.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync, readdirSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';

process.chdir(fileURLToPath(new URL('../', import.meta.url)));
const read = path => readFileSync(path, 'utf8');
const json = path => JSON.parse(read(path));
const node = json('bindings/node/package.json');
const wasm = json('bindings/wasm/package.json');
const targets = json('bindings/node/targets.json');
const solver = json('../bin-packing/bindings/node/package.json');
const workflow = read('.github/workflows/verify.yml');
const metadata = JSON.parse(execFileSync('cargo', ['metadata','--locked','--no-deps','--format-version=1']));
const crate = metadata.packages.find(p => p.name === 'cut-planning');
const {version} = crate;
const dependency = crate.dependencies.find(d => d.name === 'bin-packing');
assert.equal(crate.publish, null);
assert.match(version, /^\d+\.\d+\.\d+$/);
assert.equal(dependency.req, '^' + read('../bin-packing/Cargo.toml').match(/^version = "([^"]+)"/m)[1]);
assert.equal(dependency.req, '^' + solver.version);
assert(workflow.includes("inputs.packing_ref || 'v" + solver.version + "'"));
assert.equal(read('.github/workflows/coverage.yml').match(/^\s*ref: (\S+)/m)?.[1], 'v' + solver.version);
for (const pkg of metadata.packages) assert.equal(pkg.version, version);
function checkListing(pkg) {
  assert(pkg.description?.trim(), pkg.name + ' is missing a description');
  assert.equal(pkg.homepage, crate.repository + '#readme');
  for (const term of ['cutting-stock','cnc']) assert(pkg.keywords.includes(term), pkg.name + ' missing ' + term);
  if (pkg.name !== crate.name) {
    assert.equal(pkg.license, crate.license);
    assert.equal(pkg.bugs.url, crate.repository + '/issues');
    assert.equal(pkg.repository.url, 'git+' + crate.repository + '.git');
  }
}
checkListing(crate);
assert(read(crate.readme).includes('```rust'), 'The crate README needs a Rust example');
for (const pkg of [node,wasm]) {
  checkListing(pkg);
  assert.equal(pkg.version, version);
  assert.equal(pkg.private, undefined);
  assert.equal(pkg.publishConfig.access, 'public');
}
assert.equal(node.name, '@0xdoublesharp/cut-planning');
assert.equal(wasm.name, node.name + '-wasm');
assert.equal(Object.keys(targets).length, 6);
assert.deepEqual(Object.values(targets).sort(), solver.napi.targets.toSorted());
assert.deepEqual(Object.values(targets).sort(),
  [...workflow.matchAll(/^\s+target: ([\w-]+)$/gm)].map(m => m[1]).sort());
assert.deepEqual(node.optionalDependencies,
  Object.fromEntries(Object.keys(targets).map(key => [node.name + '-' + key, version])));
assert.equal(Object.keys(wasm.exports).length, 13);
for (const variant of ['','/one-d','/two-d','/planning']) {
  for (const flavor of ['','/web','/nodejs']) assert(wasm.exports['.' + variant + flavor]);
}
if (process.env.RELEASE_TAG) assert.equal(process.env.RELEASE_TAG, 'v' + version);
console.log('Release versions and target matrix agree for', version);

const dir = process.argv[2];
if (dir) {
  const missing = new Set([node.name, wasm.name, ...Object.keys(node.optionalDependencies)]);
  for (const file of readdirSync(dir)) {
    assert(file.endsWith('.tgz'));
    const tar = flag => execFileSync('tar', [flag, join(dir,file), ...(flag.includes('O') ? ['package/package.json'] : [])],
      {encoding:'utf8'});
    const pkg = JSON.parse(tar('-xOzf'));
    assert(missing.delete(pkg.name), 'Unexpected or duplicate package ' + pkg.name);
    checkListing(pkg);
    assert.equal(file, pkg.name.slice(1).replace('/','-') + '-' + version + '.tgz');
    assert.equal(pkg.version, version);
    assert.equal(pkg.private, undefined);
    assert.equal(pkg.scripts, undefined);
    assert.equal(pkg.publishConfig.access, 'public');
    const files = new Set(tar('-tzf').trim().split('\n'));
    for (const path of ['README.md','LICENSE',pkg.main,...Object.values(pkg.exports ?? {})
        .flatMap(value => typeof value === 'string' ? [value] : Object.values(value))]) {
      assert(files.has('package/' + path.replace(/^\.\//,'')), file + ' missing ' + path);
    }
    if (pkg.name === node.name) assert.deepEqual(pkg.optionalDependencies, node.optionalDependencies);
    else if (pkg.name === wasm.name) assert.deepEqual(pkg.exports, wasm.exports);
    else {
      const [os, cpu] = pkg.name.slice(node.name.length+1).split('-');
      assert.deepEqual(pkg.os, [os]);
      assert.deepEqual(pkg.cpu, [cpu]);
      assert.deepEqual(pkg.libc, os === 'linux' ? ['glibc'] : undefined);
      assert.equal(pkg.main, 'cut-planning.node');
    }
  }
  assert.deepEqual([...missing], []);
  console.log('All native, wrapper and WASM tarballs verified');
}
