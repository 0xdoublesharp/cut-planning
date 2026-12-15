<img src="https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/cut-planning.png" width="104" align="right" alt="Cut Planning beaver">

# @0xdoublesharp/cut-planning

[![Node.js 18+](https://img.shields.io/badge/Node.js-18%2B-43853d)](https://nodejs.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

**Give customers a material quote and the shop a cutting plan.** Turn a
parts list into a printable saw guide or a timed CNC route. The native
Node.js package includes layout search and TypeScript declarations.

| Job | What you can do |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Bars and rails** — Keep the same stop setting for equal lengths in a row. Skip the last cut when the remaining piece is already the right length. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Sheet goods** — Follow the cuts from a full sheet to finished panels. Each step shows the reference edge and which pieces to keep. |
| ![Beaver with a cutting diagram](https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/workshop.png) | **Workshop planning** — Compare the time you could save with an extra sheet. Set limits on open sheets and parts waiting for another cut. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **CNC routing** — Cut slots before outlines, plan tool changes, and cut parts nested inside a hole before releasing the surrounding material. |

## Make a printable saw guide

```sh
npm install @0xdoublesharp/cut-planning
```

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

## Sheet count, cutting time, and offcuts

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

## Installation and platform support

Keep optional dependencies enabled so npm selects the native binary for
macOS, glibc Linux, or Windows on x64 or ARM64. On other platforms, use
[WebAssembly for Node.js](https://github.com/0xdoublesharp/cut-planning/blob/main/bindings/wasm/README.md).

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
