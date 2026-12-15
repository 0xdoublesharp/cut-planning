# Cut Planning

[![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-b7410e)](https://www.rust-lang.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

Turn packed bars and sheets into saw schedules, compare layouts by machine time,
track usable offcuts, and plan CNC routes. Cut Planning re-exports the
[Bin Packing](https://crates.io/crates/bin-packing) types so Rust applications
can pass layouts directly to the planner.

[Rust modules](https://github.com/0xdoublesharp/cut-planning/tree/main/src) · [Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [GitHub](https://github.com/0xdoublesharp/cut-planning)

## Schedule three cuts for four panels

Use Rust 1.99 or later. To try the example from a checkout, follow the
[source build guide](https://github.com/0xdoublesharp/cut-planning/blob/main/docs/releasing.md#build-from-source).
Run `cargo doc --all-features --no-deps --open` there to browse the Rust API.

```sh
cargo add cut-planning@0.1.0-rc.1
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
