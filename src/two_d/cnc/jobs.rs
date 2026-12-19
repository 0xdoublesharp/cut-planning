//! Score complete layouts one sheet at a time, then replay only the winners.
use super::*;
use crate::two_d::SheetLayout2D;
use std::collections::{BTreeMap, VecDeque};

/// Limits on retained output and the route cache. Sheet workspace limits
/// apply independently. Streaming never consumes the collection budgets.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CncOptions {
    /// Maximum retained route and placement key bytes. Zero disables caching.
    pub cache_bytes: usize,
    /// Maximum operations returned across all collected plans.
    pub max_output_operations: usize,
    /// Maximum prerequisite indices returned across all collected plans.
    pub max_output_prerequisites: usize,
}

impl Default for CncOptions {
    fn default() -> Self {
        Self {
            cache_bytes: 8 * 1024 * 1024,
            // A WASM collector must accommodate both Rust data and its
            // serialized copy in linear memory before transferring to JS.
            max_output_operations: if cfg!(target_arch = "wasm32") { 1_000_000 } else { 4_000_000 },
            max_output_prerequisites: if cfg!(target_arch = "wasm32") {
                4_000_000
            } else {
                16_000_000
            },
        }
    }
}

/// Resource that made a particular layout unschedulable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetResource {
    /// Number of expanded paths.
    Operations,
    /// Number of prerequisite references across those paths.
    Prerequisites,
}

/// First exceeded budget for one rejected candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetRejection {
    /// Sheet count of the rejected layout.
    pub sheet_count: usize,
    /// Zero-based sheet within that layout.
    pub sheet_index: usize,
    /// Resource exceeding the limit.
    pub resource: SheetResource,
    /// Requested amount on that sheet.
    pub observed: u64,
    /// Maximum amount per sheet.
    pub limit: u64,
}

/// A collected plan plus diagnostics. The original [JobPlan] remains usable
/// in struct literals. The JSON representation keeps its fields at the root.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankedJobPlan {
    /// Fastest eligible plan.
    #[serde(flatten)]
    pub plan: JobPlan,
    /// First exceeded sheet budget for each rejected layout in the bounded shortlist.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rejections: Vec<SheetRejection>,
}

/// Predicted result of scoring. Poll the session through completion for delivery.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CncSummary {
    /// Number of sheets in the selected layout.
    pub sheet_count: usize,
    /// Total operations across the selected sheets.
    pub operation_count: u64,
    /// Estimated machine time, including any configured loading cost.
    pub total_seconds: f64,
    /// Number of candidates fully scored.
    pub candidates_scored: usize,
    /// Candidates rejected on sheet capacity, in trial order.
    pub rejections: Vec<SheetRejection>,
}

/// One complete sheet with source identities preserved across repeated patterns.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlannedSheet {
    /// Zero-based delivery index.
    pub sheet_index: usize,
    /// Source stock row.
    pub stock_index: usize,
    /// Selected placement geometry.
    pub layout: SheetLayout2D,
    /// Source demand row for each placement.
    pub demand_indices: Vec<usize>,
    /// Zero-based source copy within the demand row for each placement.
    pub copy_indices: Vec<usize>,
    /// Scheduled operations in sheet coordinates.
    pub plan: SheetPlan,
}

// Validate cycles once per template, even when every layout exceeds capacity.
// An explicit stack keeps arbitrarily long prerequisite chains off the call stack.
fn check_cycles(ops: &[Operation]) -> Result<(), CncError> {
    let mut state = vec![0u8; ops.len()];
    let mut stack = Vec::new();
    for root in 0..ops.len() {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        stack.push((root, 0));
        while let Some((i, next)) = stack.last_mut() {
            if let Some(&parent) = ops[*i].after.get(*next) {
                *next += 1;
                match state[parent] {
                    1 => return Err(CncError::Cycle),
                    0 => {
                        state[parent] = 1;
                        stack.push((parent, 0));
                    }
                    _ => {}
                }
            } else {
                state[*i] = 2;
                stack.pop();
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Counts {
    operations: u64,
    prerequisites: u64,
}

impl Counts {
    fn add(&mut self, row: Self, copies: u64) -> Result<(), CncError> {
        let add = |v: u64, n: u64| {
            n.checked_mul(copies)
                .and_then(|part| v.checked_add(part))
                .ok_or(CncError::InvalidParameter("CNC count overflow"))
        };
        self.operations = add(self.operations, row.operations)?;
        self.prerequisites = add(self.prerequisites, row.prerequisites)?;
        Ok(())
    }
}

struct Source<'a> {
    machine: &'a Machine,
    templates: &'a [Vec<Operation>],
    profile: Option<MotionProfile>,
}

impl Source<'_> {
    fn validate(
        &self,
        problem: &TwoDProblem,
    ) -> Result<(Vec<Clearance2D>, Vec<Counts>, Counts), CncError> {
        Timing::new(self.machine, self.profile.unwrap_or_default())?;
        if self.templates.len() != problem.demands.len() {
            return Err(CncError::InvalidParameter("one template per demand"));
        }
        if problem.sheets.iter().any(|s| s.edge_kerf_relief) {
            return Err(CncError::InvalidParameter("CNC requires physical stock bounds"));
        }
        let mut gaps = Vec::new();
        let mut counts = Vec::new();
        let mut total = Counts::default();
        for (demand, ops) in problem.demands.iter().zip(self.templates) {
            if ops.is_empty() {
                return Err(CncError::InvalidParameter("nonempty templates required"));
            }
            validate_operations(self.machine, ops)?;
            check_cycles(ops)?;
            let mut clearance = 0;
            let mut row = Counts { operations: ops.len() as u64, prerequisites: 0 };
            for (index, op) in ops.iter().enumerate() {
                if [op.start, op.end].iter().any(|p| p[0] > demand.width || p[1] > demand.height) {
                    return Err(CncError::InvalidOperation {
                        index,
                        reason: "endpoint outside source part",
                    });
                }
                clearance = clearance.max(self.machine.tools[op.tool].clearance);
                row.prerequisites += op.after.len() as u64;
            }
            gaps.push(Clearance2D::uniform(clearance));
            counts.push(row);
            total.add(row, demand.quantity as u64)?;
        }
        Ok((gaps, counts, total))
    }

    fn rank(
        &self,
        problem: TwoDProblem,
        options: TwoDOptions,
        limits: &CandidateOptions2D,
        selection: Selection,
        cache: &mut Cache,
    ) -> Result<Ranking, CncError> {
        let (gaps, counts, total) = self.validate(&problem)?;
        let candidates =
            solve_2d_clearance_candidates(&problem, options, &selection.limits(limits), &gaps)?;
        self.score(candidates, selection, &counts, total, cache)
    }

    fn score(
        &self,
        candidates: impl IntoIterator<Item = IndexedSolution2D>,
        selection: Selection,
        counts: &[Counts],
        total: Counts,
        cache: &mut Cache,
    ) -> Result<Ranking, CncError> {
        let mut ranked =
            Ranking { best: BTreeMap::new(), rejections: Vec::new(), scored: 0, total };
        for packing in candidates {
            if let Some(rejection) = preflight(&packing, counts, total)? {
                ranked.rejections.push(rejection);
                continue;
            }
            let mut profile = self.profile;
            let mut seconds = 0.;
            for (layout, rows) in packing.solution.layouts.iter().zip(&packing.demand_indices) {
                let cost = if let Some((route, last_tool)) = cache.get(layout, rows, profile) {
                    let seconds = route.total_seconds;
                    carry(&mut profile, last_tool);
                    seconds
                } else {
                    self.score_sheet(layout, rows, &mut profile, cache)?
                };
                seconds += cost;
            }
            if !seconds.is_finite() {
                return Err(CncError::InvalidParameter("total time overflow"));
            }
            ranked.scored += 1;
            let key = selection.group(packing.solution.sheet_count);
            if ranked.best.get(&key).is_none_or(|old| {
                seconds < old.seconds
                    || (seconds == old.seconds
                        && packing.solution.is_better_than(&old.packing.solution))
            }) {
                ranked.best.insert(key, Winner { packing, seconds });
            }
        }
        if ranked.scored == 0 {
            return Err(if ranked.rejections.is_empty() {
                CncError::NoLayout
            } else {
                CncError::SheetCapacity(ranked.rejections)
            });
        }
        Ok(ranked)
    }

    fn expand(&self, layout: &SheetLayout2D, rows: &[usize]) -> Vec<Operation> {
        // The candidate passed preflight before any template expansion.
        let n = rows.iter().map(|&row| self.templates[row].len()).sum();
        let mut operations = Vec::with_capacity(n);
        for (part, &row) in layout.placements.iter().zip(rows) {
            let base = operations.len();
            for op in &self.templates[row] {
                operations.push(Operation {
                    start: transform(part, op.start),
                    end: transform(part, op.end),
                    after: op.after.iter().map(|i| base + i).collect(),
                    tool: op.tool,
                    distance: op.distance,
                });
            }
        }
        operations
    }

    fn score_sheet(
        &self,
        layout: &SheetLayout2D,
        rows: &[usize],
        profile: &mut Option<MotionProfile>,
        cache: &mut Cache,
    ) -> Result<f64, CncError> {
        let operations = self.expand(layout, rows);
        let timing = Timing::new(self.machine, profile.unwrap_or_default())?;
        let route = route::schedule(&timing, &operations)?;
        cache.save(layout, rows, *profile, &route, &operations);
        carry(profile, route.order.last().map(|&i| operations[i].tool));
        Ok(route.total_seconds)
    }

    fn sheet(
        &self,
        layout: &SheetLayout2D,
        rows: &[usize],
        profile: &mut Option<MotionProfile>,
        cache: &mut Cache,
    ) -> Result<SheetPlan, CncError> {
        let operations = self.expand(layout, rows);
        let mut placement_indices = Vec::with_capacity(operations.len());
        for (index, &row) in rows.iter().enumerate() {
            placement_indices.resize(placement_indices.len() + self.templates[row].len(), index);
        }
        let route = if let Some((route, _)) = cache.get(layout, rows, *profile) {
            route.clone()
        } else {
            let timing = Timing::new(self.machine, profile.unwrap_or_default())?;
            let route = route::schedule(&timing, &operations)?;
            cache.save(layout, rows, *profile, &route, &operations);
            route
        };
        carry(profile, route.order.last().map(|&i| operations[i].tool));
        Ok(SheetPlan { operations, placement_indices, route })
    }
}

fn carry(profile: &mut Option<MotionProfile>, tool: Option<usize>) {
    if let Some(p) = profile {
        p.mounted_tool = tool.or(p.mounted_tool);
    }
}

// Byte-budgeted FIFO route cache covering repeated and alternating sheet patterns.
// Templates, tooling and calibration are immutable for its entire lifetime.
// Copy IDs and display labels have no effect on a route.
type Key = (usize, u32, u32, u32, u32, bool);
fn keys<'a>(layout: &'a SheetLayout2D, rows: &'a [usize]) -> impl Iterator<Item = Key> + 'a {
    layout
        .placements
        .iter()
        .zip(rows)
        .map(|(p, &row)| (row, p.x, p.y, p.width, p.height, p.rotated))
}

struct CacheEntry {
    incoming: Option<usize>,
    last_tool: Option<usize>,
    geometry: Box<[Key]>,
    route: Route,
    size: usize,
}

struct Cache {
    limit: usize,
    used: usize,
    entries: VecDeque<CacheEntry>,
}

impl Cache {
    fn new(limit: usize) -> Self {
        Self { limit, used: 0, entries: VecDeque::new() }
    }

    fn get(
        &self,
        layout: &SheetLayout2D,
        rows: &[usize],
        profile: Option<MotionProfile>,
    ) -> Option<(&Route, Option<usize>)> {
        let incoming = profile.and_then(|p| p.mounted_tool);
        self.entries
            .iter()
            .rev()
            .find(|e| {
                e.incoming == incoming
                    && e.geometry.len() == rows.len()
                    && keys(layout, rows).eq(e.geometry.iter().copied())
            })
            .map(|e| (&e.route, e.last_tool))
    }

    fn save(
        &mut self,
        layout: &SheetLayout2D,
        rows: &[usize],
        profile: Option<MotionProfile>,
        route: &Route,
        operations: &[Operation],
    ) {
        const MAX_ENTRIES: usize = 64;
        let size = size_of::<CacheEntry>()
            + rows.len() * size_of::<Key>()
            + route.order.len() * size_of::<usize>();
        if size > self.limit {
            return;
        }
        while self.entries.len() >= MAX_ENTRIES || size > self.limit - self.used {
            self.used -= self.entries.pop_front().map_or(0, |old| old.size);
        }
        self.used += size;
        self.entries.push_back(CacheEntry {
            incoming: profile.and_then(|p| p.mounted_tool),
            last_tool: route.order.last().map(|&i| operations[i].tool),
            geometry: keys(layout, rows).collect(),
            route: route.clone(),
            size,
        });
    }
}

fn preflight(
    packing: &IndexedSolution2D,
    counts: &[Counts],
    total: Counts,
) -> Result<Option<SheetRejection>, CncError> {
    let sheet_count = packing.solution.sheet_count;
    let invalid = CncError::InvalidParameter("inconsistent packing result");
    if [
        packing.solution.layouts.len(),
        packing.stock_indices.len(),
        packing.demand_indices.len(),
        packing.copy_indices.len(),
    ]
    .iter()
    .any(|&n| n != sheet_count)
        || !packing.solution.unplaced.is_empty()
    {
        return Err(invalid);
    }
    let mut observed = Counts::default();
    let mut rejection = None;
    for (sheet_index, rows) in packing.demand_indices.iter().enumerate() {
        if rows.len() != packing.solution.layouts[sheet_index].placements.len()
            || rows.len() != packing.copy_indices[sheet_index].len()
        {
            return Err(invalid);
        }
        let mut sheet = Counts::default();
        for &row in rows {
            let Some(&count) = counts.get(row) else { return Err(invalid) };
            sheet.add(count, 1)?;
        }
        observed.add(sheet, 1)?;
        for (resource, observed, limit) in [
            (SheetResource::Operations, sheet.operations, MAX_OPERATIONS as u64),
            (SheetResource::Prerequisites, sheet.prerequisites, MAX_DEPENDENCIES as u64),
        ] {
            if observed > limit {
                rejection.get_or_insert(SheetRejection {
                    sheet_count,
                    sheet_index,
                    resource,
                    observed,
                    limit,
                });
            }
        }
    }
    if observed.operations != total.operations || observed.prerequisites != total.prerequisites {
        return Err(invalid);
    }
    Ok(rejection)
}

struct Winner {
    packing: IndexedSolution2D,
    seconds: f64,
}
struct Ranking {
    best: BTreeMap<usize, Winner>,
    rejections: Vec<SheetRejection>,
    scored: usize,
    total: Counts,
}

fn collect_plans(
    source: Source<'_>,
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    config: CncOptions,
    selection: Selection,
) -> Result<Vec<RankedJobPlan>, CncError> {
    let mut cache = Cache::new(config.cache_bytes);
    let ranked = source.rank(problem, options, limits, selection, &mut cache)?;
    let mut output = Counts::default();
    output.add(ranked.total, ranked.best.len() as u64)?;
    if output.operations > config.max_output_operations as u64
        || output.prerequisites > config.max_output_prerequisites as u64
    {
        return Err(CncError::OutputBudget(output.operations, output.prerequisites));
    }
    ranked
        .best
        .into_values()
        .map(|Winner { packing, seconds }| {
            let mut profile = source.profile;
            let sheets = packing
                .solution
                .layouts
                .iter()
                .zip(&packing.demand_indices)
                .map(|(layout, rows)| source.sheet(layout, rows, &mut profile, &mut cache))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(RankedJobPlan {
                plan: JobPlan {
                    packing,
                    sheets,
                    total_seconds: seconds,
                    candidates_scored: ranked.scored,
                },
                rejections: ranked.rejections.clone(),
            })
        })
        .collect()
}

/// Collect the fastest complete plan within the supplied retention budgets.
///
/// # Errors
/// As for [solve_cnc_profiled]. Use [start_cnc] to avoid retaining all output.
pub fn solve_cnc_with_options(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
    profile: Option<MotionProfile>,
    config: CncOptions,
) -> Result<RankedJobPlan, CncError> {
    collect_plans(
        Source { machine, templates, profile },
        problem,
        options,
        limits,
        config,
        Selection::Overall,
    )?
    .pop()
    .ok_or(CncError::NoLayout)
}

/// Collect winners by sheet count, charging all returned plans to the output budget.
///
/// # Errors
/// As for [solve_cnc_by_sheet_count].
pub fn solve_cnc_by_sheet_count_with_options(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
    profile: Option<MotionProfile>,
    config: CncOptions,
) -> Result<Vec<RankedJobPlan>, CncError> {
    collect_plans(
        Source { machine, templates, profile },
        problem,
        options,
        limits,
        config,
        Selection::BySheetCount,
    )
}

struct Pattern {
    layout: SheetLayout2D,
    stock: usize,
    rows: Vec<usize>,
    repeats: usize,
}

struct Replay {
    patterns: VecDeque<Pattern>,
    copies: Vec<usize>,
    machine: Machine,
    templates: Vec<Vec<Operation>>,
    profile: Option<MotionProfile>,
    cache: Cache,
}

/// Pull selected sheets in packing order. The session retains templates,
/// placement patterns and at most one cached route, never previous output sheets.
pub struct CncSession {
    summary: CncSummary,
    replay: Option<Replay>,
    delivered: usize,
    cancelled: bool,
}

/// Score candidates and prepare the fastest result for incremental delivery.
/// Consecutive identical sheets share a single placement pattern. The packing
/// solver still materializes its input candidates during selection.
///
/// # Errors
/// Rejects invalid job data, invalid packing, or no schedulable candidates.
/// Output collection limits are ignored. Sheet budgets always apply.
pub fn start_cnc(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: Machine,
    templates: Vec<Vec<Operation>>,
    profile: Option<MotionProfile>,
    config: CncOptions,
) -> Result<CncSession, CncError> {
    let mut cache = Cache::new(config.cache_bytes);
    let source = Source { machine: &machine, templates: &templates, profile };
    let ranked = source.rank(problem, options, limits, Selection::Overall, &mut cache)?;
    let Winner { packing, seconds } = ranked.best.into_values().next().ok_or(CncError::NoLayout)?;
    let summary = CncSummary {
        sheet_count: packing.solution.sheet_count,
        operation_count: ranked.total.operations,
        total_seconds: seconds,
        candidates_scored: ranked.scored,
        rejections: ranked.rejections,
    };
    let mut copies = vec![0; templates.len()];
    let patterns = compress(packing, &mut copies)?;
    copies.fill(0);
    let replay = Replay { patterns, copies, machine, templates, profile, cache };
    let replay = (!replay.patterns.is_empty()).then_some(replay);
    Ok(CncSession { summary, replay, delivered: 0, cancelled: false })
}

// Only compress a preflighted winner. Row order alone is insufficient
// because two sheets with the same parts may have different placements.
fn compress(
    packing: IndexedSolution2D,
    copies: &mut [usize],
) -> Result<VecDeque<Pattern>, CncError> {
    let mut patterns = VecDeque::<Pattern>::new();
    for (((layout, stock), rows), ids) in packing
        .solution
        .layouts
        .into_iter()
        .zip(packing.stock_indices)
        .zip(packing.demand_indices)
        .zip(packing.copy_indices)
    {
        // IndexedSolution2D assigns copies in canonical placement order.
        // Verify that invariant before replacing expanded IDs with counters.
        for (&row, id) in rows.iter().zip(ids) {
            if copies[row] != id {
                return Err(CncError::InvalidParameter("noncanonical copy index"));
            }
            copies[row] += 1;
        }
        if let Some(last) = patterns.back_mut()
            && last.stock == stock
            && last.rows == rows
            && last.layout == layout
        {
            last.repeats += 1;
        } else {
            patterns.push_back(Pattern { layout, stock, rows, repeats: 1 });
        }
    }
    Ok(patterns)
}

impl CncSession {
    /// Score of the winning layout, independent of delivery progress.
    pub fn summary(&self) -> &CncSummary {
        &self.summary
    }

    /// Number of complete sheets delivered so far.
    pub fn delivered(&self) -> usize {
        self.delivered
    }

    /// Release queued input, templates and cached routes immediately.
    pub fn cancel(&mut self) {
        if self.replay.take().is_some() {
            self.cancelled = true;
        }
    }

    /// Schedule the next whole sheet. Returns None after successful completion.
    ///
    /// # Errors
    /// Cancellation or a failed replay ends delivery. A partial delivery
    /// must never be treated as a complete job.
    pub fn next_sheet(&mut self) -> Result<Option<PlannedSheet>, CncError> {
        if self.cancelled {
            return Err(CncError::Cancelled);
        }
        let Some(replay) = self.replay.as_mut() else { return Ok(None) };
        let Some(pattern) = replay.patterns.front_mut() else {
            self.replay = None;
            return Ok(None);
        };
        let source = Source {
            machine: &replay.machine,
            templates: &replay.templates,
            profile: replay.profile,
        };
        let plan = match source.sheet(
            &pattern.layout,
            &pattern.rows,
            &mut replay.profile,
            &mut replay.cache,
        ) {
            Ok(plan) => plan,
            Err(err) => {
                self.cancel();
                return Err(err);
            }
        };
        let copy_indices = pattern
            .rows
            .iter()
            .map(|&row| {
                let id = replay.copies[row];
                replay.copies[row] += 1;
                id
            })
            .collect();
        let sheet = PlannedSheet {
            sheet_index: self.delivered,
            stock_index: pattern.stock,
            layout: pattern.layout.clone(),
            demand_indices: pattern.rows.clone(),
            copy_indices,
            plan,
        };
        self.delivered += 1;
        pattern.repeats -= 1;
        if pattern.repeats == 0 {
            replay.patterns.pop_front();
        }
        if replay.patterns.is_empty() {
            self.replay = None;
        }
        Ok(Some(sheet))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::two_d::solve_2d_indexed;

    fn order() -> TwoDProblem {
        serde_json::from_value(serde_json::json!({
            "sheets":[{"name":"stock","width":5,"height":2}],
            "demands":[{"name":"panel","width":2,"height":2,"quantity":3,"can_rotate":false},
                       {"name":"panel","width":2,"height":2,"quantity":2,"can_rotate":false}]
        }))
        .expect("rectangular order")
    }

    #[test]
    fn inconsistent_candidate_never_counts_as_a_capacity_rejection() {
        let p = order();
        let layout = solve_2d_indexed(&p, Default::default()).expect("indexed layout");
        let counts = [Counts { operations: 2, prerequisites: 1 }; 2];
        let total = Counts { operations: 10, prerequisites: 5 };
        assert_eq!(preflight(&layout, &counts, total), Ok(None));
        let invalid = Err(CncError::InvalidParameter("inconsistent packing result"));
        for corrupt in [
            |s: &mut IndexedSolution2D| s.stock_indices.clear(),
            |s: &mut IndexedSolution2D| s.solution.layouts[0].placements.clear(),
            |s: &mut IndexedSolution2D| s.copy_indices[0].clear(),
            |s: &mut IndexedSolution2D| s.demand_indices[0][0] = 2,
        ] {
            let mut broken = layout.clone();
            corrupt(&mut broken);
            assert_eq!(preflight(&broken, &counts, total), invalid);
        }
        assert_eq!(preflight(&layout, &counts, Counts { operations: 9, ..total }), invalid);
        assert_eq!(preflight(&layout, &counts, Counts { prerequisites: 6, ..total }), invalid);
        let mut partial = layout;
        partial.solution.unplaced.push(p.demands[0].clone());
        assert_eq!(preflight(&partial, &counts, total), invalid);
    }

    #[test]
    fn replay_compression_keeps_distinct_placements_and_rejects_duplicate_copies() {
        let mut p = order();
        p.demands.truncate(1);
        p.demands[0].quantity = 4;
        let layout = solve_2d_indexed(&p, Default::default()).expect("two repeated sheets");
        assert_eq!(layout.solution.sheet_count, 2);
        let compressed = compress(layout.clone(), &mut [0]).expect("repeated");
        assert_eq!(compressed.len(), 1);
        assert_eq!(compressed[0].repeats, 2);
        let mut shifted = layout.clone();
        for part in &mut shifted.solution.layouts[1].placements {
            part.x += 1;
        }
        assert_eq!(compress(shifted, &mut [0]).expect("offset").len(), 2);
        let mut duplicate = layout;
        duplicate.copy_indices[1][0] = 0;
        assert!(matches!(
            compress(duplicate, &mut [0]),
            Err(CncError::InvalidParameter("noncanonical copy index"))
        ));
    }

    #[test]
    fn forward_prerequisites_and_replay_failure_do_not_leak_partial_sheets() {
        let machine = Machine {
            tools: vec![Tool { feed_per_minute: 60., clearance: 0 }],
            rapid_per_minute: 60.,
            change_seconds: 0.,
            engage_seconds: 0.,
        };
        let op = Operation { tool: 0, start: [0, 0], end: [0, 0], distance: 0., after: vec![] };
        let ops = vec![Operation { after: vec![1], ..op.clone() }, op];
        let mut stream = start_cnc(
            order(),
            Default::default(),
            &Default::default(),
            machine,
            vec![ops; 2],
            None,
            CncOptions { cache_bytes: 0, ..Default::default() },
        )
        .expect("start");
        let first = stream.next_sheet().expect("first").expect("sheet");
        assert_eq!(first.plan.operations[0].after, [1]);
        // Inject a replay failure after a successful first pull.
        stream.replay.as_mut().expect("pending").machine.rapid_per_minute = 0.;
        assert_eq!(stream.next_sheet(), Err(CncError::InvalidParameter("rapid speed")));
        assert_eq!(stream.delivered(), 1);
        assert!(stream.replay.is_none());
        assert_eq!(stream.next_sheet(), Err(CncError::Cancelled));
    }

    #[test]
    fn dependency_budgets_apply_before_route_or_contour_expansion() {
        let machine = Machine {
            tools: vec![Tool { feed_per_minute: 60., clearance: 0 }],
            rapid_per_minute: 60.,
            change_seconds: 0.,
            engage_seconds: 0.,
        };
        let op = Operation {
            tool: 0,
            start: [0, 0],
            end: [0, 0],
            distance: 0.,
            after: vec![0; MAX_DEPENDENCIES + 1],
        };
        let error = CncError::InvalidParameter("sheet dependency budget");
        assert_eq!(plan_route(&machine, std::slice::from_ref(&op)), Err(error.clone()));
        let contour = Contour {
            points: vec![[0, 0], [1, 1]],
            tools: vec![0],
            after: op.after,
            ..Default::default()
        };
        assert_eq!(
            plan_contours(&machine, &[contour], Default::default()).expect_err("budget"),
            error
        );
    }

    #[test]
    fn route_cache_respects_zero_limit_and_entry_cap() {
        let route = Route {
            order: vec![],
            tool_changes: 0,
            rapid_distance: 0.,
            rapid_seconds: 0.,
            cutting_seconds: 0.,
            total_seconds: 0.,
            exact_order: true,
        };
        let make_layout = |x: u32| SheetLayout2D {
            sheet_name: "s".into(),
            width: 100,
            height: 100,
            cost: 1.,
            placements: vec![Placement2D {
                name: "p".into(),
                x,
                y: 0,
                width: 1,
                height: 1,
                rotated: false,
            }],
            used_area: 1,
            waste_area: 9999,
            kerf_area: 0,
            largest_usable_drop_area: 0,
            sum_sq_usable_drop_areas: 0,
        };
        let mut disabled = Cache::new(0);
        let empty = SheetLayout2D { placements: vec![], ..make_layout(0) };
        disabled.save(&empty, &[], None, &route, &[]);
        assert!(disabled.entries.is_empty());

        let mut bounded = Cache::new(1024 * 1024);
        for x in 0..65u32 {
            bounded.save(&make_layout(x), &[0], None, &route, &[]);
        }
        assert_eq!(bounded.entries.len(), 64);
        assert!(bounded.get(&make_layout(0), &[0], None).is_none());
        assert!(bounded.get(&make_layout(64), &[0], None).is_some());
    }
}
