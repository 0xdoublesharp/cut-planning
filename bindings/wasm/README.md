<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning-wasm

[![Node.js 18+](https://img.shields.io/badge/Node.js-18%2B-43853d)](https://nodejs.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

Turn a parts list into a printable saw guide or estimate a CNC route's
running time. Compute locally in a browser, worker, or Node.js 18+.
Layout search and TypeScript types are included. No native addon is required.

```sh
npm install @0xdoublesharp/cut-planning-wasm
```

## Fit four panels on one sheet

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

## From layout to machine operations

The bird names refer to the [Bin Packing](https://github.com/0xdoublesharp/bin-packing#choose-a-solver) layouts. A layout tells you where the parts fit.
A plan tells you which piece to pick up, where to cut and when to change settings.

| Input | How the planner uses it |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Harrier · bars** — `plan1dCuts` uses the original stock and packed lengths. It keeps the stop setting for consecutive equal lengths and skips the last cut if the remaining piece already fits. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Kestrel · sheets** — `plan2dSawCuts` follows each workpiece through the splits. Each pass removes a blade-width strip. The plan records which edge touches the fence and which pieces the pass produces. |
| ![Beaver with a cutting diagram](https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/workshop.png) | **Workshop · parts list** — `solveWorkshopBySheetCount` schedules competing layouts. Limit the number of open sheets and pieces set aside. Supply a timing profile to compare the best estimated time found at each sheet count. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **Osprey · nested parts** — `planIrregular` accepts a complete polygon layout on a scaled grid. It schedules parts inside a hole before cutting the surrounding pocket. Supply the permitted tools for each part. |

### Sheet count, cutting time and offcuts

Compare `job.time.total_seconds` and `job.steps.length` across timed workshop plans.
A layout with fewer sheets can take longer if it calls for more fence changes
or rotations. `solveWithInventory` tries compatible offcuts before new stock.
After accepting a plan, save `available` and `next_id` together for the next job.

### CNC routing

For prepared CNC paths, `planRoute` looks for the fastest order
while respecting prerequisites. It uses exact search through 14 operations
and can handle up to 20 exactly when dependencies narrow the choices.
Larger jobs start with greedy routes and try moving groups of operations.
A true `exact_order` confirms a minimum time under the machine profile.

Use the full build for all four workflows. The smaller builds expose only the operations listed below.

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
