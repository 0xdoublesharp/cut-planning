<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning-wasm

[![Node.js 18+](https://img.shields.io/badge/Node.js-18%2B-43853d)](https://nodejs.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

Plan saw cuts and CNC routes in a browser, a worker, or Node.js 18+. The package
includes TypeScript declarations and needs no native addon.

```sh
npm install @0xdoublesharp/cut-planning-wasm
```

## Plan four panels

```js
import init, { solveWorkshop } from '@0xdoublesharp/cut-planning-wasm/two-d/web'

await init()
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
console.log(job.steps.length) // 3
```

Use one length unit throughout. The 3 mm blade removes 9 mm across three passes.
Call `renderSawGuide(job, 'mm')` from the same module for a printable HTML guide.

For CNC work, use [`planContours`](https://github.com/0xdoublesharp/cut-planning/blob/main/examples/contours.mjs)
from `/planning/web` to order prepared paths with tool changes and
dependencies. Use the full build for `planIrregular` with nested parts.

## Choose a build

| Import suffix | Use |
| --- | --- |
| Package root | All operations, including irregular contours |
| `/one-d` | Chop saw plans for packed bars |
| `/two-d` | Sheet layouts, saw guides, inventory and CNC routes |
| `/planning` | Schedule existing bars, layouts, operations and contours without layout search |

Use those paths directly with a bundler that imports WASM modules.
For the browser example, resolve the package with a bundler or import map,
serve the generated WebAssembly file alongside its loader, and call `await init()`
once. Append `/nodejs` instead of `/web` for synchronous Node.js loading.
A Node application that already has a layout can use
`require('@0xdoublesharp/cut-planning-wasm/planning/nodejs')`. Choose
`/two-d/nodejs` instead if you also need `renderSawGuide`.

[Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [Native Node.js](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/node/README.md) · [Saw and CNC benchmarks](https://github.com/0xdoublesharp/cut-planning#saw-and-cnc-benchmarks)

[TypeScript API](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/index.d.ts) · [Formal verification](https://github.com/0xdoublesharp/cut-planning#formal-verification)
