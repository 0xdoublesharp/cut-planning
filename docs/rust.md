# Cut Planning

[![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-b7410e)](https://www.rust-lang.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

Turn packed bars and sheets into saw schedules, compare layouts by machine time,
track usable offcuts, and plan CNC routes. Cut Planning re-exports the
[Bin Packing](https://crates.io/crates/bin-packing) types so Rust applications
can pass layouts directly to the planner.

[API documentation](https://docs.rs/cut-planning) · [Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [GitHub](https://github.com/0xdoublesharp/cut-planning)

## Schedule three cuts for four panels

Use Rust 1.99 or later. To try the example from a checkout, follow the
[source build guide](https://github.com/0xdoublesharp/cut-planning/blob/main/docs/releasing.md#build-from-source).
Run `cargo doc --all-features --no-deps --open` there to browse the Rust API.

```sh
cargo add cut-planning@0.1
```

```rust
use cut_planning::two_d::{
    RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem, solve_2d_indexed,
    saw_plan::{SawJob2D, plan_saw_cuts},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let problem = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "Birch".into(), width: 1209, height: 600, kerf: 3,
            quantity: Some(1), cost: 1.0, edge_kerf_relief: false,
        }],
        demands: vec![RectDemand2D {
            name: "Panel".into(), width: 300, height: 600,
            quantity: 4, can_rotate: false,
        }],
    };
    let options = TwoDOptions {
        algorithm: TwoDAlgorithm::Guillotine,
        ..Default::default()
    };
    let layout = solve_2d_indexed(&problem, options)?;
    assert!(layout.solution.unplaced.is_empty());
    let job = SawJob2D::from_indexed(&problem, &layout);
    let plan = plan_saw_cuts(&job, &Default::default())?;
    assert_eq!(plan.counts.cuts, 3);
    Ok(())
}
```

Four 300 mm panels and three 3 mm blade gaps (`kerf`) fill the 1,209 mm sheet.
Use one length unit throughout. Check `unplaced` before scheduling to avoid
printing a guide for a partial order.
The indexed layout preserves source rows when labels repeat. Read `plan.operations`
in order and use `plan.workpieces` to identify each piece before and after a cut.

## From layout to machine operations

The birds identify layouts from Bin Packing. A layout tells you where the parts fit.
A plan tells you which piece to pick up, where to cut and when to change settings.

| Input | How the planner uses it |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Harrier · bars** — `one_d::cut_plan::plan_cuts` uses the original stock and packed lengths. It keeps the stop setting for consecutive equal lengths and skips the last cut if the remaining piece already fits. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Kestrel · sheets** — `two_d::saw_plan::plan_saw_cuts` follows each workpiece through the splits. Each pass removes a blade-width strip. The plan records which edge touches the fence and which pieces the pass produces. |
| ![Beaver with a cutting diagram](https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/workshop.png) | **Workshop · parts list** — `two_d::saw_plan::solve_workshop_by_sheet_count` schedules competing layouts. Limit the number of open sheets and pieces set aside. Supply a timing profile to compare the best estimated time found at each sheet count. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **Osprey · nested parts** — `two_d::cnc::plan_irregular` accepts a complete polygon layout on a scaled grid. It schedules parts inside a hole before cutting the surrounding pocket. Supply the permitted tools for each part. Enable both `two-d` and `irregular`. |

### Sheet count, cutting time and offcuts

In `two_d::saw_plan`, compare the `time` and `steps` of the returned workshop plans.
A layout with fewer sheets can take longer if it calls for more fence changes
or rotations. `two_d::reuse::solve_with_inventory` tries compatible offcuts before new stock.
After accepting a plan, save `available` and `next_id` together for the next job.

### CNC routing

For prepared CNC paths, `two_d::cnc::plan_route` looks for the fastest order
while respecting prerequisites. It uses exact search through 14 operations
and can handle up to 20 exactly when dependencies narrow the choices.
Larger jobs start with greedy routes and try moving groups of operations.
A true `exact_order` confirms a minimum time under the machine profile.

## Choose a module

| Module | Purpose |
| --- | --- |
| `one_d::cut_plan` | Order bar cuts and fence resets |
| `two_d::cut_plan` | Score geometric cut sequences for a packed sheet |
| `two_d::saw_plan` | Schedule physical cuts and compare sheet counts |
| `two_d::reuse` | Track remnants and evaluate future use |
| `two_d::cnc` | Route operations, account for tool changes, and estimate time |

The default features are `one-d` and `two-d`. Add `irregular` with `two-d` for
nested contours, `parallel` for Rayon, or `three-d` for the box solver.
For bars alone use `cargo add cut-planning --no-default-features --features one-d`.

[CNC example](https://github.com/0xdoublesharp/cut-planning/blob/main/tests/cnc.rs) · [Formal verification](https://github.com/0xdoublesharp/cut-planning#formal-verification)
