# Reuse offcuts across jobs

Use `solveWithInventory(problem, inventory, workshop)` in JavaScript or
[`solve_with_inventory`](../../src/two_d/reuse/inventory.rs) in Rust.
Pass the material grade, thickness, grain, blade kerf, and the available
rectangles. Each remnant needs a unique `id` below `next_id`.

The planner tries matching remnants before purchasing new stock. If it has to
buy stock, it also plans the order without remnants and keeps the cheaper
result, so a remnant never makes an order fail or cost more. It ignores
remnants whose shorter side is at most `2 * kerf` (and applies the same filter,
together with `options.saw.min_usable_side`, when recovering new offcuts).
Persisted remnants always disable `edge_kerf_relief`. Up to 32 stock types are
considered, including fresh sheets. Equal sizes share a row and keep their input
order. The resulting `workshop` contains the saw guide. `consumed` identifies
retired remnants. Save `available` and `next_id` together after accepting the
plan. Forecasting leaves that inventory unchanged.

## Forecast-aware recoverable offcuts

`cut_planning::two_d::reuse::evaluate_reuse(job, forecast, options)` values terminal offcuts
from a physical saw decomposition. `job` is a `SawJob2D` with explicit stock and
demand provenance. Maximal free rectangles from ordinary layout metrics are not
necessarily physically recoverable, disjoint pieces.

The evaluator greedily places weighted future parts with required kerf and
vertical-then-horizontal splits, retaining disjoint residual rectangles. It
supports 32 layouts, 128 current placements, 64 forecast shapes and up to 512
future placement attempts. Forecast rows may contain up to 4,096 pieces in total.
Weights order future demand; the supplied forecast is not a demand prediction or
a proof of future value. Mixed blade kerfs need separate jobs.

`cut_planning::two_d::reuse::solve_2d_with_reuse(problem, options, forecast, reuse)` evaluates
a bounded candidate family while retaining the ordinary baseline. Improved
forecast score must not worsen unplaced quantity. Sheet count and material cost
default to the baseline ceilings; explicit overrides can relax either, with
inventory caps always hard. Equal forecast scores use the ordinary comparator.
The baseline must admit a physical saw decomposition.

Current jobs support eight stocks, 64 demands, 128 parts, and up to 32 sheets
(matching `evaluate_reuse`), beam width 1–32 and multistart runs 1–16. The
rotation threshold is capped at eight; default seed is zero.
`max_candidate_solves` is 1–8 and `max_future_parts` is 1–512. The largest stock
area times quantity must fit in `u64`. Material ceilings and unsupported
physical decompositions fail with `ReuseError2D`.

See [forecast evaluation](../../src/two_d/reuse.rs) and [option defaults](../reference.md).
