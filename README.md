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

**Know which piece to pick up next, which edge goes against the fence,
and when to change the setting.**

Turn a parts list into a printable saw guide, or plan a CNC route around
tool changes and the order of operations. Compare material cost and estimated
cutting time before you buy the plywood.

| Job | What you can do |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Bars and rails** — Keep the same stop setting for equal lengths in a row. Skip the last cut when the remaining piece is already the right length. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Sheet goods** — Follow the cuts from a full sheet to finished panels. Each step shows the reference edge and which pieces to keep. |
| ![Beaver with a cutting diagram](docs/workshop.png) | **Workshop planning** — Compare the time you could save with an extra sheet. Set limits on open sheets and parts waiting for another cut. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **CNC routing** — Cut slots before outlines, plan tool changes, and cut parts nested inside a hole before releasing the surrounding material. |

[Rust](docs/rust.md) · [Node.js](bindings/node/README.md) · [WebAssembly](bindings/wasm/README.md) · [Examples](examples)

## Choose a package

| Runtime | Install |
| --- | --- |
| Rust 1.99+ | `cargo add cut-planning` |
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

## Working with layouts

For placement coordinates and material estimates alone, use
[Bin Packing](https://github.com/0xdoublesharp/bin-packing).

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

### Stream a large order

`startCnc` scores eligible layouts and returns one complete sheet at a time.
It skips candidates that exceed a sheet budget. Use `summary().rejections`
to inspect the affected sheet and resource. The material ceilings still
apply. A job with no eligible layout fails before delivery.

```js
const { startCnc } = require('@0xdoublesharp/cut-planning');
const problem = {
  sheets: [{ name: 'Birch', width: 600, height: 300, quantity: 50 }],
  demands: [{ name: 'Panel', width: 300, height: 300, quantity: 100, can_rotate: false }]
};
const machine = {
  tools: [{ feed_per_minute: 1200, clearance: 0 }],
  rapid_per_minute: 6000, change_seconds: 0, engage_seconds: 1
};
const templates = [[{ tool: 0, start: [20, 20], end: [80, 20], distance: 60 }]];
const stream = startCnc(problem, machine, templates);
for (const { sheet_index, layout, copy_indices, plan } of stream) {
  console.log(sheet_index, layout.sheet_name, copy_indices.length, plan.route.total_seconds);
}
```

Each template belongs to a demand row. Consecutive identical sheets share a
placement pattern. Copy identifiers remain distinct. A motion profile carries
the mounted tool between sheets. Breaking out of the loop releases pending
work. For manual delivery call `nextSheet()` and use `dispose()` to stop early.

The rectangular collectors default to 4 million operations and 16 million
prerequisite references across the returned plans on native platforms.
WebAssembly defaults to 1 million operations and 4 million references to
leave room for JSON conversion. Adjust these with
`max_output_operations` and `max_output_prerequisites` in the final options
argument. Streaming bypasses these retention budgets. Both modes use an
8 MiB route cache by default. Set `cache_bytes` to zero to disable it.

### Route CAD geometry

Use `startIrregularPrecise` with a validated nest to keep signed coordinates,
lines, arcs and circles. `planIrregularPrecise` collects the entire result.
Supply the machine's rates, acceleration and clearances in output units.
`origin` locates machine home in source units. `y_down` flips the vertical
axis and arc direction. Both `source_unit` and `output_unit` accept `mm`
or `inch` and default to `mm`. For fractional gaps, supply `tool_clearances`
in machine tool order. For example, `[0.125]` requires an eighth of an inch
for a single tool in inch mode. Each minimum can only increase the tool's
integer clearance.

For line-only output, set `linearize` and a positive `max_deviation`.
An optional `resolution` shares this error budget with chord approximation.
The planner rejects collapsed features and layouts where it cannot verify
the required clearances. Each path identifies the source placement,
component, hole and original segments.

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

To run the Rust example locally, [build from source](docs/releasing.md#build-from-source)
and run `cargo run --locked --example saw_planner`.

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

[![Rust lines 99.71%, branches 99.34%](https://img.shields.io/badge/Rust_0.3.1-99.71%25_lines_%C2%B7_99.34%25_branches-brightgreen)](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml)

The 0.3.1 snapshot on macOS ARM64 covered 4,507 of 4,520 production Rust
lines and 1,210 of 1,218 branches. [CI](.github/workflows/coverage.yml) checks both against a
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
