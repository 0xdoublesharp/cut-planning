// Build bindings first, then run: node bindings/test/saw-performance-node.cjs
const { measure, measureStrips } = require('./saw-performance.cjs');
const os = require('node:os');
const result = { environment: { node: process.version, platform: process.platform, arch: process.arch, cpu: os.cpus()[0].model } };
for (const [name, path] of [['native','/index.cjs'], ['wasm','/nodejs.cjs']]) {
  const api = require(process.env.CUT_PLANNING_DIST + path);
  result[name] = { grids: measure(api), strips: measureStrips(api) };
}
console.log(JSON.stringify(result, null, 2));
