# Cut planning

Plan cuts on layouts from the sibling `bin-packing` repository.
The Rust crate reads its packing types directly. Keep both repositories
next to each other while developing the two packages locally.

- [Chop saw](docs/one-d/README.md)
- [Table saw, panel saw and rectangular router paths](docs/two-d/README.md)
- [Workpiece-aware scheduling](docs/two-d/saw-planner.md)
- [Recoverable offcuts](docs/two-d/reuse.md)

For Rust applications that previously imported packing and planning together,
a Cargo dependency alias keeps the existing import paths.

```toml
[dependencies]
bin-packing = { package = "cut-planning", path = "../cut-planning", features = ["three-d", "irregular", "parallel"] }
```

New applications can use `cut_planning` for schedules and `bin_packing`
for solvers. Use `two_d::solve_2d_indexed` followed by
`two_d::saw_plan::SawJob2D::from_indexed` to preserve identity when part
names repeat.

### Cut plans

After solving, you can generate an ordered cut plan for any `OneDSolution` or
`TwoDSolution`. The cut planner is a pure post-processor — it reads a finished
layout and emits a per-bar or per-sheet sequence of `CutStep`s optimized for a
chosen shop cost model. The solver is not re-run.

**Entry points:**

- `cut_planning::one_d::cut_plan::plan_cuts(&problem, &solution, &options) -> Result<CutPlanSolution1D, CutPlanError>`
- `cut_planning::two_d::cut_plan::plan_cuts(&solution, &options) -> Result<CutPlanSolution2D, CutPlanError>`

**Presets:** `ChopSaw` in 1D; `TableSaw`, `PanelSaw` and `CncRouter` in 2D.
See the [preset costs](docs/reference.md#cutplanpresetcosts).

Any cost field on the options struct overrides the preset default. Pass
`..CutPlanOptions2D::default()` to accept all preset defaults.

**Output:**

- `CutPlanSolution1D` — contains `bar_plans: Vec<BarCutPlan1D>` and a
  solution-level `total_cost`. Each `BarCutPlan1D` carries:
  - `steps: Vec<CutStep1D>` — ordered `Cut` and `FenceReset` steps.
  - `total_cost`, `num_cuts`, `num_fence_resets`.
- `CutPlanSolution2D` — contains `sheet_plans: Vec<SheetCutPlan2D>` and a
  solution-level `total_cost`. Each `SheetCutPlan2D` carries:
  - `steps: Vec<CutStep2D>` — ordered `Cut`, `LineCut`, `Rotate`,
    `FenceReset`, `ToolUp`, `ToolDown`, and `Travel` steps.
  - `total_cost`, `num_cuts`, `num_rotations`, `num_fence_resets`,
    `num_tool_ups`, `travel_distance`.

Total cost is the linear sum:
`num_cuts * cut_cost + num_rotations * rotate_cost + num_fence_resets * fence_reset_cost + num_tool_ups * tool_up_down_cost + travel_distance * travel_cost`.

**Errors (`CutPlanError`, `#[non_exhaustive]`):**

- `NonGuillotineNotCuttable { sheet_name }` — the layout cannot be expressed
  as a sequence of full guillotine cuts, and the `TableSaw` or `PanelSaw`
  preset was requested. Switch to `CncRouter` or re-solve with
  `guillotine_required = true`.
- `InvalidOptions(String)` — a cost field is negative, `NaN`, or infinite.

**Quick example (Rust):**

```rust
use cut_planning::two_d::{
    RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem, solve_2d,
    cut_plan::{CutPlanOptions2D, CutPlanPreset2D, plan_cuts},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let problem = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "plywood".into(),
            width: 96,
            height: 48,
            cost: 1.0,
            quantity: None,
            kerf: 2,
            edge_kerf_relief: false,
        }],
        demands: vec![
            RectDemand2D { name: "panel-a".into(), width: 24, height: 18, quantity: 4, can_rotate: true },
            RectDemand2D { name: "panel-b".into(), width: 12, height: 12, quantity: 6, can_rotate: true },
        ],
    };

    let solution = solve_2d(problem, TwoDOptions { algorithm: TwoDAlgorithm::Auto, guillotine_required: true, ..Default::default() })?;

    let cut_plan = plan_cuts(
        &solution,
        &CutPlanOptions2D { preset: CutPlanPreset2D::TableSaw, ..Default::default() },
    )?;

    println!("total cut plan cost: {}", cut_plan.total_cost);
    for sheet_plan in &cut_plan.sheet_plans {
        println!("  {}: {} steps, cost {:.2}", sheet_plan.sheet_name, sheet_plan.steps.len(), sheet_plan.total_cost);
    }

    Ok(())
}
```

## CNC schedules

Use `two_d::cnc::plan_route` for existing paths or `two_d::cnc::solve_cnc` to
compare packed layouts. Give each demand row a list of operations with an
assigned tool, part-local entry and exit points, path length and prerequisite
indices. For instance, make the perimeter depend on the pocket and drill
operations. Part rotation also rotates the endpoints. The largest required
tool clearance sets a minimum inter-part gap on all stocks. Larger stock gaps
are preserved. Edge overhang is rejected.

The planner first caps sheet count, total waste and price at the complete
baseline unless overridden. It scores qualifying layouts by estimated
cutting, engagement, rapid travel and tool-change time. Rates are in stock
units per minute and times are in seconds. Each sheet starts at the origin
with its first tool mounted and ends at the last exit. The time estimate
excludes sheet loading, acceleration and return to home.

Within each sheet the planner finds the minimum-time order for up to 12
operations using subset dynamic programming. For larger routes it tries two
dependency-aware greedy orders and keeps the faster one. The job limit is
512 operations. Layout search is bounded. Callers provide the paths and
remain responsible for tool choice, cutter compensation, workholding and
machine-specific output. This library emits schedules only.

## Local builds

Use the adjacent packing checkout with its indexed-layout API. Both packages
are local development builds. The released packing version lacks this API.

- `./scripts/check-quality.sh` tests Rust. Set `CUT_PLANNING_PROOFS` to the
  packing proof directory in a disposable build to replay Lean certificates.
- Set absolute `CARGO_TARGET_DIR` and `CUT_PLANNING_DIST` paths, install the
  `wasm32-unknown-unknown` target and `wasm-bindgen-cli` matching Cargo.lock,
  and run `./bindings/build.sh`. The output package exports the native addon,
  `/nodejs` for Node WASM and `/web` with a default async initializer.
- For `./scripts/check-bindings.sh`, set `TMPDIR`, `BIN_PACKING_NODE` (built
  package directory), `BIN_PACKING_WASM` (built Node WASM file) and optionally
  `TSC_PATH` (TypeScript compiler JS file). The script compares actual results
  across all three targets. See [the declarations](bindings/index.d.ts).

The local JavaScript package preserves `plan1dCuts`, `plan2dCuts` and
`plan2dSawCuts`. Use `planRoute` for paths already on a sheet, `solveCnc`
for per-part templates and `solveSaw` for material-capped saw schedules.
