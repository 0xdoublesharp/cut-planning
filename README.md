<img src="docs/cut-planning.png" width="128" align="right" alt="Cut Planning beaver">

# Cut Planning

Turn a cut list into a printable saw guide or a timed CNC route. Compare
the fastest plans at each sheet count, keep track of usable offcuts and
see which piece to pick up for the next pass.

[Rust API](https://docs.rs/cut-planning) · [Node.js](bindings/node/README.md) · [WebAssembly](bindings/wasm/README.md) · [Examples](examples)

## Four panels from one sheet

![Four 300 mm panels and three 3 mm cuts fit a 1,209 mm sheet](docs/panel-cuts.svg)

```sh
npm install @0xdoublesharp/cut-planning
```

```js
const { solveWorkshop, renderSawGuide } = require('@0xdoublesharp/cut-planning')
const job = solveWorkshop({
  sheets: [{ name: 'Birch', width: 1209, height: 600, kerf: 3 }],
  demands: [{ name: 'Panel', width: 300, height: 600, quantity: 4, can_rotate: false }]
})
require('node:fs').writeFileSync('cuts.html', renderSawGuide(job, 'mm'))
```

Open `cuts.html` offline. Use the arrow keys to step through the passes or
print the complete guide. Each diagram shows the reference edge, blade
width and which pieces to keep for later cuts.

## Pick a workflow

| Job | Entry point | Example |
| --- | --- | --- |
| Cut stock to length | `plan1dCuts` | [Chop saw](docs/one-d/README.md) |
| Schedule a packed sheet | `plan2dSawCuts` | [Indexed layouts](examples/saw-planner.mjs) |
| Compare sheets and cutting time | `solveWorkshopBySheetCount` | [Material and time](docs/two-d/effort-aware-packing.md) |
| Combine remnants and new stock | `solveWithInventory` | [Offcut accounting](docs/two-d/reuse.md) |
| Order contours and tool changes | `planContours` | [Shared edges](examples/contours.mjs) |
| Compare CNC layouts | `solveCncBySheetCount` | [Machine and operation types](bindings/index.d.ts) |

Use one length unit throughout a job. Feed rates are in units per minute,
acceleration in units per second squared, and setup and loading times in
seconds. Estimates depend on your machine profile. The planner produces
schedules. Check workholding, clearances and machine limits before producing
controller instructions.

## Browser and worker builds

```sh
npm install @0xdoublesharp/cut-planning-wasm
```

```js
import init, { solveWorkshop } from '@0xdoublesharp/cut-planning-wasm/two-d/web'
await init()
```

Use `/one-d` for bars, `/two-d` for sheets or the full build for irregular
shapes. Already have placements from [Bin Packing](https://github.com/0xdoublesharp/bin-packing)?
Use `/planning` to skip loading the layout search. Each variant supports
[bundlers, browsers and Node.js](bindings/wasm/README.md).

## Rust

```sh
cargo add cut-planning@0.1
```

The default features cover bars and sheets. Enable `irregular` for nested
contours. Use `solve_2d_indexed` and `SawJob2D::from_indexed` to preserve
part identity when labels repeat. See the [Rust example](examples/saw_planner.rs)
and [saw model](docs/two-d/saw-planner.md).

## Migrating from Bin Packing 0.7

Keep packing imports in Bin Packing 0.8. Move `plan1dCuts`, `plan2dCuts`,
`plan2dSawCuts` and their result types here. The [layout post-processor](docs/two-d/README.md)
returns geometric steps. For machine settings and piece ancestry, pass
`{ problem, layouts: solution.layouts, stock_indices, demand_indices }`
from `solve2dIndexed` to `plan2dSawCuts`.

[Build and test](docs/releasing.md) · [MIT license](LICENSE)
