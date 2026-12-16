# Scaling CNC planning across large orders

Proposed design for Rust, native Node and WebAssembly. The acceptance targets describe workloads. They do not define permanent input limits or imply compatibility with a particular controller.

**Design goal.** Increasing the number of sheets at fixed sheet complexity should leave the planner's working memory approximately flat when streaming. Measure input storage, planner allocations, retained output and binding overhead separately. A consumer that requests every operation in one response will still need memory proportional to that response.

## 1. Let valid layouts compete

Start in [CNC layout ranking](../../src/two_d/cnc/mod.rs). This change can ship independently of higher packing limits.

- Validate machine settings, templates, tool references, endpoints and dependency cycles once, before ranking. Compute each template's operation and prerequisite counts once. Use checked arithmetic for multiplication and accumulation.
- Before expanding a candidate, sum those counts by demand row on each physical sheet. Apply sheet limits to operations and prerequisite references. Apply vertex and path limits when handling contours. Include the sheet index, resource, observed count and limit in a structured rejection.
- Skip only candidates that exceed a sheet budget. Propagate bad input, inconsistent packing data, arithmetic errors and cancellation. Keep the existing material ceilings, timing comparison and deterministic tie breaks. Reset the starting tool for each candidate.
- Count only complete scores in `candidates_scored`. Distinguish no layouts returned from all returned layouts exceeding capacity. Keep bounded rejection summaries. For comparisons by sheet count, return successful groups and expose rejected groups in the new diagnostics.

**Acceptance.** Use injected candidate fixtures so small test limits exercise both candidate orders. With six parts at 41,667 operations each, a single sheet exceeds 250,000 by two. The four-plus-two split must survive when material limits permit it. Test exact limits, one over, dependency overflow, no candidates, all rejected and invalid templates. Repeat for both ranking APIs.

## 2. Plan one sheet at a time

Extract a shared sheet planner from [rectangular scheduling](../../src/two_d/cnc/mod.rs) and [irregular planning](../../src/two_d/cnc/nested.rs). Keep geometry preparation specific to each input. Share resource accounting, routing, timing and result delivery.

1. **Score.** Read one candidate at a time. Expand and route one sheet, accumulate its duration and release its operations. Preserve the existing difference between independent sheets and profiles that carry the mounted tool across sheets. Charge loading once per nonempty sheet. Retain only the best score and a replayable layout reference per requested group.
2. **Deliver.** Replay the selected candidate deterministically. Yield one sheet per request with stable stock, demand, copy and placement identities. A caller with an already validated layout can skip ranking. Never publish a losing candidate. Report completion only after the last sheet, with final counts and time. Cancellation or a failed consumer stops further work and releases state.
3. **Keep current APIs.** Implement the existing full-result calls as collectors. Move the million-operation check out of job validation. Give collectors a documented, overridable output budget and a specific error directing large jobs to streaming. Keep separate budgets for search effort, per-sheet workspace and retained output. Check before allocating. Avoid splitting one physical sheet into independently routed chunks, which can violate prerequisites.
4. **Reuse repeated sheets.** Cache one route within a job under a byte budget. Templates, dependencies, approved tools and machine calibration stay fixed for that job. Compare the incoming tool and every placement's source row, position, dimensions and rotation exactly. Remap copy identities, account for every load and carry the actual final tool. Cache eviction must not change results.

**Trade-off.** Replaying a winner costs a second routing pass but avoids storing every candidate's expanded toolpaths. If a layout cannot be replayed, require a caller-provided replay source or budget its retention explicitly. Never silently restart packing with a different seed.

**Bin Packing handoff.** The current clearance-aware search returns a vector of layouts. Consume that through an adapter first. For bounded end-to-end memory, coordinate a clearance-aware visitor with replayable sheets or repeated patterns, stable source indices and a way to stop early. A visitor returning a complete expanded order still costs memory proportional to placements. Preserve inventory, spacing, material ceilings and demand conservation across the entire order. The Cut Planning tests can use a synthetic sheet source before this interface ships.

**Bindings.** Add a pull-based session in [Rust bindings](../../bindings/src/lib.rs) and expose it through [JavaScript](../../bindings/api.js) and [TypeScript](../../bindings/index.d.ts). Register shared templates once. Accept bounded input batches and return one sheet or bounded buffers per call. Provide explicit cancellation and disposal. Keep the existing [JSON dispatcher](../../bindings/src/request.rs) for small jobs. Avoid serializing a complete order before the first pull. Use checked JS-safe counters or a documented lossless encoding for larger totals.

## 3. Preserve machining geometry

Add a separate segment-based path API alongside the existing integer polygon API. Reuse the line, arc and circle definitions from Bin Packing where their semantics match. Keep original geometry available through [contour selection](../../src/two_d/cnc/contours.rs) and [routing](../../src/two_d/cnc/route.rs).

- Declare units, coordinate origin, axis directions, output resolution and allowed deviation. Use signed sheet-local coordinates and finite, checked transforms. Convert speeds, acceleration, clearance and lengths consistently. Preserve the current strict grid behavior for existing callers.
- Preserve full circles, arc centers, sweep and traversal direction. Transform endpoints and centers together. Reverse winding on reflection and when changing handedness. Calculate cutting length from the actual path. Keep segment and placement identities through entry selection, reversal and approved common cuts.
- Prefer analytic curves. Offer an explicit polyline fallback for downstream consumers that require it. Budget chord error and output rounding together. Revalidate closure, holes, winding, containment and minimum clearances after approximation. Reject collapsed features, ambiguity or excessive error with the offending feature and measured deviation. Preserve pocket and outline dependencies.
- Keep controller postprocessing, CAD file parsing and cutter compensation outside this planner. Never treat a packing approximation as an approved tool-center path.

**Acceptance.** Test full and partial circles, arcs exceeding 180 degrees, mirrored and rotated parts, nested holes, negative origins, inch and millimeter equivalents, near-tangent geometry and features smaller than the requested grid. Verify analytic length, direction, source identity, maximum deviation and cut order independently.

## Release checks

Bin Packing 0.8.2 includes large rectangular candidate searches and irregular nesting for production orders. Use the [matching tagged checkout](../releasing.md#build-from-source) for these checks. When updating Bin Packing, change the dependency, both lockfiles and the CI, coverage, proofs and release workflow pins together. Confirm `cargo metadata --locked --all-features --format-version 1` against the tagged checkout before running the suites.

To repeat the scale checks, use the following commands with the matching local Bin Packing checkout and the project's build environment.

```sh
cargo test --release --locked --all-features --test cnc -- --include-ignored
cargo test --release --locked --example cnc_stream_scale -- --nocapture
cargo run --release --locked --example cnc_stream_scale
CNC_SCALE=1 ./scripts/check-bindings.sh
node bindings/test/cnc-scale.mjs
```

Add small regressions to [Rust CNC tests](../../tests/cnc.rs) and the [binding contract](../../bindings/test/contract.mjs). Run scale cases explicitly in release mode. Tests marked ignored need a separate invocation.

| Workload | Required observation |
| --- | --- |
| Two sheets of 300 operations and 21 sheets of 50,000 | Both stream completely. The latter exercises 1,050,000 operations. |
| 100,000 pieces on 50 sheets, 25 operations per piece | Deliver 2.5 million operations, with every source copy accounted for. |
| One million pieces on 100 sheets, 25 operations per piece | Stress 25 million operations without retaining prior sheets. |
| 2,000 and 10,000 parts per sheet, each with 24 holes | Replay 50,000 and 250,000 operations. Every hole precedes its outline. |
| 250,000 octagonal contours with eight approved tools | Bound the search to 2 million entry and tool combinations. Keep every tool available. |
| 32 distinct sheets across two stock rows, 8,192 operations each | Compare every routed path, sheet, source row and copy against the collector with caching on and off. |
| WebAssembly rectangular collector | Return 1 million operations and reject 1,000,100 under the default budget. |
| Repeated, mixed and unique sheets, changing tools, slow consumer and cancellation | Verify identical scores and identities with caching on and off. Confirm bounded queues and cleanup. |

Measure peak live allocations after warm-up on 10, 100 and 1,000 equal-complexity sheets with a discarding consumer and fixed cache budget. Proposed threshold for the streaming planner is at most 10% growth from 100 to 1,000 sheets. Track native peak resident memory, WASM linear memory, JS heap, elapsed planning time, time to first selected sheet and estimated machine time separately. Compare route quality against known small optima and feasible baseline routes on large fixtures.

Run focused checks after each stage, then the project quality and binding checks once for the integrated changes. Record results separately for Rust, native Node, Node WASM and browser workers. Include actual browser runs to capture worker transfers and memory limits. Publish supported sizes only for combinations that pass.
