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
Heuristic routes compare two searches, one favoring the mounted tool, and try
moving and reversing groups of operations within a fixed work limit. Above 512
operations the searches sample nearby paths. Each sheet accepts up to 250,000
operations and 4 million prerequisite references. Contour input allows
4 million vertices per sheet. Small contour jobs are solved exactly over every
sampled entry, direction, approved tool and order.
For dense contours the planner samples fewer entry points to keep at most
2 million entry and tool combinations. Every approved tool remains eligible.
A true `exact_order` confirms a minimum time under the machine profile.

For nested parts, pass a complete polygon layout on a scaled grid to
`planIrregular` with the permitted tools for each part.

### Large orders and CAD paths

For rectangular jobs, `startCnc` takes the same arguments as `solveCnc`.
It scores the candidate layouts once and returns a single-use stream. Call
`summary()` for the winning job's estimated time, operation count and rejected
layouts. Pull each sheet with `nextSheet()` or iterate with `for...of`.
Each sheet includes the layout, source rows, copy indices and routed plan.
The optional final configuration controls `cache_bytes` for repeated sheets.
`max_output_operations` and `max_output_prerequisites` apply only when
collecting complete jobs with `solveCnc` or `solveCncBySheetCount`.
The defaults allow 4 million operations and 16 million prerequisite references.

For an existing nest, use `startIrregular` for integer grid paths or
`startIrregularPrecise` for signed coordinates, lines, arcs and circles.
Both validate the complete layout upfront and deliver one sheet at a time.
`planIrregularPrecise` collects all sheets. Precision options include
`source_unit` and `output_unit` (both default to `mm` and also accept
`inch`), the `origin` in source units and `y_down`. Supply machine rates
and clearances in output units. For fractional gaps, supply `tool_clearances`
with one minimum per machine tool. Each minimum can only increase the
tool's integer clearance. To approximate arcs with lines, set
`linearize` and specify a positive `max_deviation` in output units.

Streams are synchronous. Track progress with `delivered` and check
`status === 'completed'` before treating the order as finished. A completed
stream returns `null` on further pulls. Breaking out of a loop releases the
remaining work. When pulling manually, call `cancel()` or `dispose()` to stop early.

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
