# Chop saw cut plans

Start with a packed bar order from [Bin Packing](https://github.com/0xdoublesharp/bin-packing).
Pass the original problem and its solution to `plan1dCuts(problem, solution)`
in JavaScript or `cut_planning::one_d::cut_plan::plan_cuts(&problem, &solution, &options)`
in Rust. The planner reads the kerf from the original stock. Solve the order
again if the stock dimensions, trim, or kerf change.

## Reading a bar plan

Four 300 mm rails fit a 1,209 mm bar with a 3 mm kerf. The stop stays
at 300 mm throughout. The blade positions are measured from the prepared
end of the original bar, so they advance by 303 mm.

| Pass | Stop setting | Blade position | Stock remaining |
| --- | ---: | ---: | ---: |
| 1 | 300 mm | 300 mm | 906 mm |
| 2 | 300 mm | 603 mm | 603 mm |
| 3 | 300 mm | 906 mm | 300 mm |

The last rail already has the right length. On a longer bar with enough
surplus for another cut, a fourth pass separates it at 1,209 mm.

Remove `trim` before starting the plan. A 100-unit bar with 10 units of
trim already yields a 90-unit piece after preparation. The planner charges
no additional cut or fence reset for that piece. Preparation time and cost
are outside the model.

## Steps and costs

Read `bar_plans` in layout order. Each plan's `steps` contains a `FenceReset`
before the first cut and whenever the stop setting changes. Each `Cut`
identifies the piece and its blade position.

The `ChopSaw` preset scores a bar as
`num_cuts * cut_cost + num_fence_resets * fence_reset_cost`.
Override the [default costs](../reference.md#cutplanpresetcosts) in
`CutPlanOptions1D`. The [planner](../../src/one_d/cut_plan.rs) rejects
nonfinite or negative costs, overflow, and layouts that disagree with
the original stock, trim, inventory, or demand.
