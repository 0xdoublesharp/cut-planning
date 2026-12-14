# Sheet cut sequences

Choose the planner based on what you need to do with the layout.

| Starting point | JavaScript | Result |
| --- | --- | --- |
| Cut list and stock | `solveWorkshop` | A layout, ordered passes, and a printable guide via `renderSawGuide` |
| Existing layout with source indices | `plan2dSawCuts` | Workpieces, blade bands, and machine settings |
| Placement geometry alone | `plan2dCuts` | A geometric sequence and cost score |
| Prepared CNC paths | `planContours` | An ordered route with tool changes and estimated time |

## Why six lines can mean three cuts

In the [four-panel example](../../README.md#four-panels-from-one-sheet),
the first two panels end and begin at 300 mm and 303 mm. A 3 mm blade
removes that gap in a single pass. The same thing happens twice more.

| Pass | Piece to load | Sheet coordinates of the blade band | Fence setting |
| --- | --- | ---: | ---: |
| 1 | `S1` | 300–303 mm | 300 mm |
| 2 | `1B` | 603–606 mm | 300 mm |
| 3 | `2B` | 906–909 mm | 300 mm |

`plan2dCuts` receives the placements without the source kerf. It counts
six boundaries here, one at each edge of each gap. Use the
[physical saw planner](saw-planner.md) to obtain the three passes and
their reference edges. For repeated labels, keep the stock and demand
indices from `solve2dIndexed`.

## Scoring geometry

In Rust, call `cut_planning::two_d::cut_plan::plan_cuts(&solution, &options)`.
The [planner](../../src/two_d/cut_plan.rs) returns `sheet_plans` in layout
order, the effective costs, and a total score.

- **TableSaw and PanelSaw** reconstruct full-width or full-height splits
  directly from placements. The planner walks the cut tree depth first,
  emits `Rotate` on an axis change, and emits `FenceReset` when the position
  changes on the same axis.
- **CncRouter** visits the nearest unvisited top-left corner by Manhattan
  distance, starting at the origin. Each path traces a rectangle and
  returns to its start. The score includes tool lifts and travel. For
  tool selection and operation dependencies, use the
  [contour planner](../../examples/contours.mjs).

A layout labeled `guillotine: false` can still admit a cut tree. If the
planner returns `NonGuillotineNotCuttable`, request a new layout with
`guillotine_required = true`. `InvalidOptions` indicates an invalid cost,
overflow, or invalid placement geometry.
