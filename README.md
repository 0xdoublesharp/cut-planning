<img src="docs/cut-planning.png" width="128" align="right" alt="Cut Planning beaver">

# Cut Planning

[![CI](https://github.com/0xdoublesharp/cut-planning/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning/actions/workflows/ci.yml)
[![crate](https://img.shields.io/crates/v/cut-planning)](https://crates.io/crates/cut-planning)
[![npm](https://img.shields.io/npm/v/@0xdoublesharp/cut-planning)](https://www.npmjs.com/package/@0xdoublesharp/cut-planning)
[![WASM](https://img.shields.io/npm/v/@0xdoublesharp/cut-planning-wasm?label=wasm)](https://www.npmjs.com/package/@0xdoublesharp/cut-planning-wasm)
[![docs](https://docs.rs/cut-planning/badge.svg)](https://docs.rs/cut-planning)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml)
[![Lean and TLA+](https://img.shields.io/badge/proofs-Lean_%2B_TLA%2B-6554a4)](#formal-verification)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Turn a cut list into a printable saw guide or a timed CNC route. Compare
sheet use against cutting time, keep track of usable offcuts, and see which
piece to pick up for the next pass.

[Rust](docs/rust.md) · [Node.js](bindings/node/README.md) · [WebAssembly](bindings/wasm/README.md) · [Examples](examples)

## Choose a package

**Start with a parts list.** The Node.js and WebAssembly packages include
layout search. If you already have a layout, pass it straight to the planner.
For placement coordinates and material estimates alone, use
[Bin Packing](https://github.com/0xdoublesharp/bin-packing).

To run the Rust example locally, [build from source](docs/releasing.md#build-from-source)
and run `cargo run --locked --example saw_planner`.

| Runtime | Install |
| --- | --- |
| Rust 1.99+ | `cargo add cut-planning@0.1` |
| Node.js 18+ | `npm install @0xdoublesharp/cut-planning` |
| Browser, worker, or Node.js 18+ | `npm install @0xdoublesharp/cut-planning-wasm` |

## Four panels from one sheet

To make a printable guide, install the Node.js package, save this as
`panels.cjs`, and run `node panels.cjs`. Use whole millimeters for the sheet and parts.
The blade removes a strip of material called the *kerf* on each pass.

![Four 300 mm panels and three 3 mm cuts fit a 1,209 mm sheet](docs/panel-cuts.svg)

```js
const { solveWorkshop, renderSawGuide } = require('@0xdoublesharp/cut-planning')
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
require('node:fs').writeFileSync('cuts.html', renderSawGuide(job, 'mm'))
```

Four 300 mm panels plus 9 mm of blade cuts use the entire sheet width.
All three passes use the same 300 mm fence setting.
Open `cuts.html` offline and use the arrow keys to step
through the passes, or print the guide. Each diagram shows the reference
edge, blade width, and which pieces to keep for later cuts.

Use `solveWorkshop` for a cut list or `plan2dSawCuts` for a layout you
already have. The [geometric planner](docs/two-d/README.md) sees both
edges of each 3 mm gap. The saw planner counts each gap as one blade pass.

## From layout to machine operations

The bird names refer to the [Bin Packing](https://github.com/0xdoublesharp/bin-packing#choose-a-solver) layouts. A layout tells you where the parts fit.
A plan tells you which piece to pick up, where to cut and when to change settings.

| Input | How the planner uses it |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Harrier · bars** — `plan1dCuts` uses the original stock and packed lengths. It keeps the stop setting for consecutive equal lengths and skips the last cut if the remaining piece already fits. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Kestrel · sheets** — `plan2dSawCuts` follows each workpiece through the splits. Each pass removes a blade-width strip. The plan records which edge touches the fence and which pieces the pass produces. |
| ![Beaver with a cutting diagram](docs/workshop.png) | **Workshop · parts list** — `solveWorkshopBySheetCount` schedules competing layouts. Limit the number of open sheets and pieces set aside. Supply a timing profile to compare the best estimated time found at each sheet count. |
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

## Pick a workflow

| Job | Entry point | Example |
| --- | --- | --- |
| Cut stock to length | `plan1dCuts` | [Chop saw](docs/one-d/README.md) |
| Schedule a packed sheet | `plan2dSawCuts` | [Indexed layouts](examples/saw-planner.mjs) |
| Compare sheets and cutting time | `solveWorkshopBySheetCount` | [Material and time](docs/two-d/effort-aware-packing.md) |
| Combine remnants and new stock | `solveWithInventory` | [Offcut accounting](docs/two-d/reuse.md) |
| Order contours and tool changes | `planContours` | [Shared edges](examples/contours.mjs) |
| Route parts in an irregular nest | `planIrregular` | [Nested contours](src/two_d/cnc/nested.rs) |
| Compare CNC layouts | `solveCncBySheetCount` | [Machine and operation types](bindings/index.d.ts) |

Use one length unit throughout a job. Feed rates are in units per minute,
acceleration in units per second squared, and setup and loading times in
seconds. The planner estimates times from your machine profile. It produces
schedules and cutting guides. Check workholding, clearances, and machine
limits before converting a route to G-code.

## Browser and worker builds

```js
import init, { solveWorkshop, renderSawGuide } from '@0xdoublesharp/cut-planning-wasm/two-d/web'
await init()
```

Reuse the `solveWorkshop` call above. In a browser, `renderSawGuide(job, 'mm')`
returns an HTML string you can display in an iframe with `srcdoc`.

Use `/one-d` for bars, `/two-d` for sheets, or the full build for irregular
shapes. Already have placements from [Bin Packing](https://github.com/0xdoublesharp/bin-packing)?
Use `/planning` to skip loading the layout search. Each variant supports
[bundlers, browsers, and Node.js](bindings/wasm/README.md).

## Rust

The [Rust quick start](docs/rust.md) uses the default features for bars and
sheets. Enable `irregular` for nested contours.
Use `solve_2d_indexed` and `SawJob2D::from_indexed` to preserve
part identity when labels repeat. See the [Rust example](examples/saw_planner.rs)
and [saw model](docs/two-d/saw-planner.md).

## Formal verification

Lean proves a [lower bound on saw passes](proofs/Workshop.lean) and checks
that [accepted cut sequences](proofs/Cutting.lean) account for every piece
and the material lost to kerf. The [remnant proof](proofs/Remnant.lean)
checks the remaining length against the compiled Rust calculation.
[TLA+ proofs](proofs/Cutting.tla) cover blade position and workpiece
ownership. The [proof suite](docs/releasing.md#coverage-and-proofs) also uses TLC to
check ordering and completion in finite models and replay example schedules.
These checks do not establish that every schedule is optimal.

### Test coverage

[![Rust lines 99.81%, branches 99.36%](https://img.shields.io/badge/Rust_0.1.0-99.81%25_lines_%C2%B7_99.36%25_branches-brightgreen)](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml)

The 0.1.0 snapshot on macOS ARM64 covered 2,622 of 2,627 production Rust
lines and 775 of 780 branches. [CI](.github/workflows/coverage.yml) checks both against a
99% minimum with all features enabled. The [measurement](scripts/check-coverage.sh)
excludes test code. JavaScript, WebAssembly, and browser checks run separately.

## Saw and CNC benchmarks

On the 10 plywood jobs both workflows could cut, Cut Planning used
12 fewer sheets and 26 fewer passes. Its layout search took longer,
but the resulting schedules saved an estimated 16.04 minutes across the batch.

| Workflow | Output across paired jobs | Estimated machine time | Median solve per job |
| --- | ---: | ---: | ---: |
| Plywood · Cut Planning | 20 sheets, 229 passes | 93.01 min | 23.03 ms |
| Plywood · rectpack + Cut Planning | 32 sheets, 255 passes | 109.05 min | 3.95 ms |
| CNC · Cut Planning | 12 of 12 minimum-time routes | 1157.9 s | 0.08 ms |
| CNC · OR-Tools CP-SAT | 10 of 12 minimum-time routes | 1166.3 s | 19.14 ms |

<details>
<summary>Workloads, machine settings and reproduction</summary>

- **Plywood.** On 12 synthetic jobs, Cut Planning produced 12 valid schedules.
  The scheduler could not cut two rectpack layouts. We excluded those jobs
  from both totals. Each workflow used 2,440 × 1,220 mm sheets,
  a 3 mm blade and the same table-saw scheduler with one sheet open. Cut
  Planning prioritized sheet count, then time. rectpack 0.2.2 used
  `GuillotineBssfSas` with merging off. Every schedule was replayed.
- **CNC.** Each of 12 synthetic jobs had 6–17 operations, three tools and
  precedence constraints. OR-Tools 9.15.6755 had 150 ms per solve. An
  independent dynamic program checked the minimum time for each open route,
  including tool changes and travel. Times are model estimates.
- **Timing.** Apple M2 Max, one worker, one warm-up and five alternating
  trials per job. Totals use per-job medians. Timers cover solver calls,
  including the native Node.js binding, and exclude startup, Python model
  construction, interprocess communication and replay.

[Build the native package](docs/releasing.md), then run
`uv run scripts/benchmark.py` with the same `CUT_PLANNING_DIST` setting.
See the [jobs and reference solvers](scripts/benchmark.py) and
[machine profile and replay](scripts/benchmark.cjs).

</details>

## Migrating from Bin Packing 0.7

Keep packing imports in Bin Packing 0.8. Move `plan1dCuts`, `plan2dCuts`,
`plan2dSawCuts`, and their result types here. For machine settings and
piece ancestry, pass
`{ problem, layouts: solution.layouts, stock_indices, demand_indices }`
from `solve2dIndexed` to `plan2dSawCuts`.

[Build and test](docs/releasing.md) · [MIT license](LICENSE)
