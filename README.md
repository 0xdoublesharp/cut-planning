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

## Plywood and CNC

[The plywood example](examples/plywood.mjs) produces an offline, printable
pass guide. Set stop travel from your machine. Pass numbers refer to pieces
as oriented on the original sheet. The cut bound applies to those placements.
Keep the returned inventory snapshot only when the job is accepted.

The [shared-edge example](examples/contours.mjs) compares two closed profiles
with a shared pass. Supply compensated geometry, approved tools and dependencies.
Use a motion profile for measured travel acceleration, sheet loading and the
initial tool. Travel starts at the sheet origin and ends at the last exit.
An explicit profile carries the loaded tool across sheets. Rates use stock
units per minute and acceleration uses units per second squared.
Fixed routes are exact through 14 operations and can be exact through 20
when dependencies limit the search. Check `exact_order` on each route.
These are schedules. Verify workholding and machine limits before generating
controller instructions.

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

Run [coverage](scripts/check-coverage.sh) and [fuzzing](scripts/check-fuzz.sh)
with nightly Rust and LLVM tools. [Proof checks](scripts/check-proofs.sh)
use Lean, TLAPS with Z3, Java and a local `TLA2TOOLS` jar. Set
`CUT_PLANNING_DIST` to include the three JavaScript certificate suites.
