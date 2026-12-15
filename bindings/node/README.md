<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning

[![Node.js 18+](https://img.shields.io/badge/Node.js-18%2B-43853d)](https://nodejs.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

Turn a cut list into a printable saw guide, compare sheet cost against machine
time, or order CNC cuts so slots come before outlines. Layout search and
TypeScript declarations are included.
Keep optional dependencies enabled so npm selects the native binary for
macOS, glibc Linux, or Windows on x64 or ARM64. On other platforms, use
[WebAssembly for Node.js](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/wasm/README.md).

```sh
npm install @0xdoublesharp/cut-planning
```

## Make a printable saw guide

Save as `panels.cjs` and run `node panels.cjs`. The dimensions are in mm.
Set `kerf` to the width of material removed by each blade pass and
`can_rotate: false` to preserve the grain direction.

```js
const { solveWorkshop, renderSawGuide } = require('@0xdoublesharp/cut-planning')
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
require('node:fs').writeFileSync('cuts.html', renderSawGuide(job, 'mm'))
```

Open `cuts.html` offline to step through three passes or print the guide.
The 3 mm blade removes 9 mm across the sheet. Use one length unit throughout.

For a timed comparison, pass a machine profile to
[`solveWorkshopBySheetCount`](https://github.com/0xdoublesharp/cut-planning/blob/main/examples/plywood.mjs).
Compare `job.best.solution.sheet_count`, `job.steps.length`, and
`job.time.total_seconds` across the returned plans.

## Cut a slot before the outline

```js
const { planContours } = require('@0xdoublesharp/cut-planning')
const machine = {
  tools: [{ feed_per_minute: 1200, clearance: 0 }],
  rapid_per_minute: 6000, change_seconds: 6, engage_seconds: 1
}
const slot = { points: [[20, 20], [80, 20]], tools: [0] }
const outline = {
  points: [[0, 0], [100, 0], [100, 50], [0, 50]],
  closed: true, tools: [0], after: [0]
}
const { route } = planContours(machine, [slot, outline])
console.log(route.order, route.total_seconds)
```

`after: [0]` keeps the slot ahead of the outer cut. Tool and contour
indices start at zero. The example uses millimeters, millimeters per
minute, and seconds. Supply tool-center paths and your machine's rates
to estimate cutting time.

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

## Choose a planner

| Input | Function |
| --- | --- |
| Packed bars and the original problem | `plan1dCuts` |
| Sheet layouts and their stock and demand indices | `plan2dSawCuts` |
| A cut list with several possible sheet counts | `solveWorkshopBySheetCount` |
| Offcuts and new stock | `solveWithInventory` |
| CNC operations or contours | `planRoute` or `planContours` |

The package includes layout search. To use an existing layout from Bin Packing
0.8, keep the source indices returned by `solve2dIndexed` so repeated labels
remain distinct.

[Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [WebAssembly](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/wasm/README.md) · [Saw and CNC benchmarks](https://github.com/0xdoublesharp/cut-planning#saw-and-cnc-benchmarks)

[TypeScript API](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/index.d.ts) · [Formal verification](https://github.com/0xdoublesharp/cut-planning#formal-verification)
