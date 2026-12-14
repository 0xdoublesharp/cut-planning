# Comparing material and cutting time

Use `solveSaw` or `solveCnc` to score candidate layouts within the material
budget. By default the baseline layout sets the ceiling on stock use. Set
`max_sheet_count`, `max_material_cost` and `max_waste_area` in
`CandidateOptions2D` to set explicit limits.

Use `solveWorkshopBySheetCount` with a timing profile, or
`solveCncBySheetCount`, to compare elapsed seconds at different sheet
counts. These calls apply only the material limits you supply. They return
one feasible plan per sheet count found, in ascending sheet order.
The first entry uses the fewest sheets found during that search.

For saws, compare `time.total_seconds` and include sheet loading and setup
changes in the profile. Without a timing profile the saw planner uses your
chosen [saw objective](saw-planner.md). For CNC jobs, compare
`total_seconds` and inspect the route for each sheet. An exact route is a
property of that operation set. Candidate layout search is bounded.

[Timed plywood example](../../examples/plywood.mjs) · [CNC tests](../../tests/cnc.rs)
