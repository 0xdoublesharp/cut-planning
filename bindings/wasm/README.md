<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning-wasm

[![Node.js 18+](https://img.shields.io/badge/Node.js-18%2B-43853d)](https://nodejs.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

**Take a cutting guide to the workshop, even without Wi-Fi.** Calculate
the layout in a browser, then print the guide or save it for offline use.
Your parts list can stay on the device. The WebAssembly package also
runs in workers and Node.js 18+ and includes TypeScript types.

| Job | What you can do |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Bars and rails** — Keep the same stop setting for equal lengths in a row. Skip the last cut when the remaining piece is already the right length. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Sheet goods** — Follow the cuts from a full sheet to finished panels. Each step shows the reference edge and which pieces to keep. |
| ![Beaver with a cutting diagram](https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/workshop.png) | **Workshop planning** — Compare the time you could save with an extra sheet. Set limits on open sheets and parts waiting for another cut. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **CNC routing** — Cut slots before outlines, plan tool changes, and cut parts nested inside a hole before releasing the surrounding material. |

## Fit four panels on one sheet

```sh
npm install @0xdoublesharp/cut-planning-wasm
```

Use a bundler or import map and serve the WASM file beside its loader.
Here `kerf` is the width of material the blade removes on each pass.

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

## Sheet count, cutting time, and offcuts

Pass a timing profile to `solveWorkshopBySheetCount` and compare
`job.time.total_seconds` and `job.steps.length` across plans.
A layout with fewer sheets can take longer if it calls for more fence changes
or rotations. `solveWithInventory` tries compatible offcuts before new stock.
After accepting a plan, save `available` and `next_id` together for the next job.

## CNC routing

For prepared CNC paths, `planRoute` looks for the fastest order
while respecting prerequisites. It uses exact search through 14 operations
and can handle up to 20 exactly when dependencies narrow the choices.
Larger jobs start with greedy routes and try moving groups of operations.
A true `exact_order` confirms a minimum time under the machine profile.

For nested parts, pass a complete polygon layout on a scaled grid to
`planIrregular` with the permitted tools for each part.

## Choose a build

| Import suffix | Use |
| --- | --- |
| Package root | All operations, including irregular contours |
| `/one-d` | Chop saw plans for packed bars |
| `/two-d` | Sheet layouts, saw guides, inventory and CNC routes |
| `/planning` | Schedule existing bars, layouts, operations and contours without layout search |

Use those paths directly with a bundler that imports WASM modules.
For `/web`, call `await init()` once before solving. Append `/nodejs` instead of `/web` for synchronous Node.js loading.
A Node application that already has a layout can use
`require('@0xdoublesharp/cut-planning-wasm/planning/nodejs')`. Choose
`/two-d/nodejs` instead if you also need `renderSawGuide`.

[Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [Native Node.js](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/node/README.md) · [Saw and CNC benchmarks](https://github.com/0xdoublesharp/cut-planning#saw-and-cnc-benchmarks)

[TypeScript API](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/index.d.ts) · [Formal verification](https://github.com/0xdoublesharp/cut-planning#formal-verification)
