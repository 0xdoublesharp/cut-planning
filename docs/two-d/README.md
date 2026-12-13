## Cut plans

After solving, call `cut_planning::two_d::cut_plan::plan_cuts(&solution, &options)`
to generate an ordered cut sequence for every sheet in the solution. The planner
is a pure post-processor — it reads the finished layout and emits steps without
re-running the solver.

### Guillotine mode (TableSaw / PanelSaw)

For `TableSaw` and `PanelSaw` presets, the planner reconstructs a **cut tree**
from the placement coordinates. A guillotine-compatible layout can be expressed
as a recursive series of full-width or full-height cuts, each partitioning the
remaining region into two sub-rectangles. The planner:

1. Tries every placement boundary as a candidate cut line (vertical or
   horizontal). A candidate is valid if every placement lies entirely on one
   side.
2. Among valid candidates, prefers the axis that continues the previous cut
   (avoiding unnecessary rotations). Defaults to vertical (rip-first) at the
   start.
3. Recurses on both sub-rectangles (depth-first, left/top child first).

The emitted steps are a depth-first traversal of this tree:

- `CutStep2D::Cut { axis, position }` at each internal node.
- `CutStep2D::FenceReset { new_position }` when the fence must move between
  cuts on the same axis.
- `CutStep2D::Rotate` before any cut whose axis differs from the previous cut.

**Important:** the planner reconstructs the cut tree directly from the
placement coordinates — it does not rely on `TwoDSolution.guillotine`. A layout
produced by a non-guillotine algorithm (e.g., MaxRects on a trivial input) may
still be guillotine-cuttable; reconstruction is the authoritative test.

### CNC router mode (CncRouter)

The `CncRouter` preset handles both guillotine and non-guillotine layouts.
Instead of a cut tree, it emits a **tool path** — a per-placement outline
traversal connecting placements via lift/travel/lower moves:

- `CutStep2D::LineCut { from_x, from_y, to_x, to_y }` for each finite edge
  of the placement outline.
- `CutStep2D::ToolUp` / `CutStep2D::ToolDown` between placements.
- `CutStep2D::Travel { to_x, to_y }` from the endpoint of one placement to
  the start of the next.

Placement visit order uses a nearest-neighbor TSP approximation (starting from
each placement's top-left corner, taking the best tour) to minimize total travel
distance.

**CNC mode is the fallback for non-guillotine layouts.** If your layout was
produced by MaxRects, Skyline, or any non-guillotine algorithm and you need a
cut plan, use `CncRouter`.

### Error semantics

- `CutPlanError::NonGuillotineNotCuttable { sheet_name }` — returned when
  `TableSaw` or `PanelSaw` is requested but the layout cannot be expressed as
  a valid guillotine cut sequence. Switch to `CncRouter` or re-solve with
  `guillotine_required = true`.
- `CutPlanError::InvalidOptions(String)` — a cost field is negative, `NaN`,
  or infinite.

### Output shape

```rust
pub struct SheetCutPlan2D {
    pub sheet_name: String,
    pub sheet_index_in_solution: usize,
    pub total_cost: f64,
    pub num_cuts: usize,
    pub num_rotations: usize,
    pub num_fence_resets: usize,
    pub num_tool_ups: usize,
    pub travel_distance: u64,
    pub steps: Vec<CutStep2D>,
}

pub struct CutPlanSolution2D {
    pub preset: CutPlanPreset2D,
    pub effective_costs: EffectiveCosts2D,  // resolved cost values after overrides
    pub sheet_plans: Vec<SheetCutPlan2D>,
    pub total_cost: f64,
}
```

For a physical table/panel-saw job with workpiece ancestry, blade bands and
explicit provenance, use the [workpiece-aware saw planner](saw-planner.md).
The legacy cut sequence above is a separate layout post-processor.
It rejects overlapping parts and impossible edge overhangs. The layout
omits the source kerf, so it can only infer a minimum gap from any overhang.
Use the saw planner to check against a specific stock and blade width.
