'use strict';

const targets = require('./targets.json');
const { platform, arch } = process;
const key = Object.keys(targets).find(name => {
  const [os, cpu] = name.split('-');
  return os === platform && cpu === arch;
});
if (!key) {
  throw new Error(`No native cut-planning build for ${platform}/${arch} on this system. Use @0xdoublesharp/cut-planning-wasm/nodejs.`);
}
const name = '@0xdoublesharp/cut-planning-' + key;
let addon;
try {
  addon = require(name);
} catch (cause) {
  let missingGlibc = false;
  if (platform === 'linux') {
    try {
      missingGlibc = !process.report?.getReport?.()?.header?.glibcVersionRuntime;
    } catch {}
  }
  if (missingGlibc) {
    throw new Error(`No native cut-planning build for ${platform}/${arch} on this system. Use @0xdoublesharp/cut-planning-wasm/nodejs.`, { cause });
  }
  throw new Error(`Could not load ${name}. Install optional dependencies or use @0xdoublesharp/cut-planning-wasm/nodejs.`, { cause });
}
module.exports = addon;
