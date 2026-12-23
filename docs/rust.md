# Cut Planning

[![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-b7410e)](https://www.rust-lang.org/)
[![Rust line and branch coverage gate](https://github.com/0xdoublesharp/cut-planning/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/0xdoublesharp/cut-planning#test-coverage)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](https://github.com/0xdoublesharp/cut-planning/blob/main/LICENSE)

**Find out what saving a sheet will cost in shop time.** Compare layouts
by saw passes, setup changes, and estimated machine time. Build the
cut sequence directly from [Bin Packing](https://crates.io/crates/bin-packing)
layouts using the same Rust types.

| Job | What you can do |
| --- | --- |
| ![Harrier](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/harrier.png) | **Bars and rails** — Keep the same stop setting for equal lengths in a row. Skip the last cut when the remaining piece is already the right length. |
| ![Kestrel](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/kestrel.png) | **Sheet goods** — Follow the cuts from a full sheet to finished panels. Each step shows the reference edge and which pieces to keep. |
| ![Beaver with a cutting diagram](https://raw.githubusercontent.com/0xdoublesharp/cut-planning/main/docs/workshop.png) | **Workshop planning** — Compare the time you could save with an extra sheet. Set limits on open sheets and parts waiting for another cut. |
| ![Osprey](https://raw.githubusercontent.com/0xdoublesharp/bin-packing/main/docs/solvers/osprey.png) | **CNC routing** — Cut slots before outlines, plan tool changes, and cut parts nested inside a hole before releasing the surrounding material. |

## Schedule three cuts for four panels

```sh
cargo add cut-planning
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

## Sheet count, cutting time, and offcuts

Call `two_d::saw_plan::solve_workshop_by_sheet_count` with a timing profile
and compare the `time` and `steps` of the returned plans.
A layout with fewer sheets can take longer if it calls for more fence changes
or rotations. `two_d::reuse::solve_with_inventory` tries compatible offcuts before new stock.
After accepting a plan, save `available` and `next_id` together for the next job.

## CNC routing

For prepared CNC paths, `two_d::cnc::plan_route` looks for the fastest order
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
`two_d::cnc::plan_irregular` with the permitted tools for each part.

For large rectangular orders, call `two_d::cnc::start_cnc` and consume
`next_sheet()?` until it returns `None`. The session scores layouts before
delivery. Its summary includes predicted machine time, operation count and
sheet budget rejections. Call `cancel()` or drop the session to stop.
Consecutive copies of the same layout share a placement pattern. The
packing search still materializes candidate layouts during selection.

Use `solve_cnc_with_options` or `solve_cnc_by_sheet_count_with_options`
to adjust full-result budgets and inspect layout rejections alongside
`RankedJobPlan::plan`. Native defaults allow 4 million operations and
16 million prerequisites across returned plans. WebAssembly defaults to
1 million operations and 4 million prerequisites. Streaming applies only
the sheet limits. Set `CncOptions::cache_bytes` to zero to disable route reuse.

With the `irregular` feature, `start_irregular` streams grid paths.
`start_irregular_precise` preserves signed coordinates and circular arcs.
Set `PrecisionOptions` for inch or millimeter conversion, home in source
units and vertical axis direction. Machine settings use the output unit.
For fractional gaps, set `tool_clearances` to one minimum per machine tool.
The planner uses the larger of each minimum and the tool's integer clearance.
For checked polyline conversion, enable `linearize` and supply a positive
`max_deviation` that covers chord approximation and any grid rounding.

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

## Build and API reference

[API documentation](https://docs.rs/cut-planning) · [Examples](https://github.com/0xdoublesharp/cut-planning/tree/main/examples) · [GitHub](https://github.com/0xdoublesharp/cut-planning)

Use Rust 1.99 or later. To try the example from a checkout, follow the
[source build guide](https://github.com/0xdoublesharp/cut-planning/blob/main/docs/releasing.md#build-from-source).
Run `cargo doc --all-features --no-deps --open` there to browse the Rust API.

[CNC example](https://github.com/0xdoublesharp/cut-planning/blob/main/tests/cnc.rs) · [Formal verification](https://github.com/0xdoublesharp/cut-planning#formal-verification)
