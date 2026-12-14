//! Tool-aware sequencing for one sheet and material-constrained layout selection.
//!
//! Lengths use the same units as the packing job. Rates are units per minute,
//! times are seconds. Operations summarize paths supplied by the caller.
//! No controller code, stock holding or cutter compensation is inferred.

mod contours;
mod route;
pub use contours::*;
mod timing;
use super::{
    CandidateOptions2D, IndexedSolution2D, Placement2D, Selection, TwoDOptions, TwoDProblem,
    solve_2d_clearance_candidates, spacing::Clearance2D,
};
use serde::{Deserialize, Serialize};
use timing::Timing;
pub use timing::*;

/// Cutting parameters for one tool in the machine's tool list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    /// Cutting feed in stock units per minute.
    pub feed_per_minute: f64,
    /// Required gap between finished parts for this tool. Zero for internal operations.
    pub clearance: u32,
}

/// Constant-speed timing model. Every sheet starts at the origin with the
/// first requested tool mounted. The route ends at the last operation's exit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    /// Tool identifiers are zero-based indices into this list.
    pub tools: Vec<Tool>,
    /// Speed of a straight-line move between operations.
    pub rapid_per_minute: f64,
    /// Time for one transition between different tools.
    pub change_seconds: f64,
    /// Combined approach, plunge and retract time per operation.
    pub engage_seconds: f64,
}

/// A path with fixed entry, exit, tool and prerequisite operations.
/// Include all passes in the distance. A point operation may have distance zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    /// Index in [Machine::tools].
    pub tool: usize,
    /// Entry point, in sheet coordinates or unrotated part-local coordinates.
    pub start: [u32; 2],
    /// Exit point in the same frame as the entry.
    pub end: [u32; 2],
    /// Total length traveled at the tool's cutting feed.
    pub distance: f64,
    /// Operations that must finish before this one starts. Indices are
    /// relative to the same list, so a template can be reused on every copy.
    #[serde(default)]
    pub after: Vec<usize>,
}

/// One ordered route with a breakdown of estimated machine time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// Original operation indices, each appearing once.
    pub order: Vec<usize>,
    /// Number of changes after the first mounted tool.
    pub tool_changes: usize,
    /// Non-cutting travel including travel to the first operation.
    pub rapid_distance: f64,
    /// Seconds spent traveling with the tool clear.
    pub rapid_seconds: f64,
    /// Seconds spent cutting at feed.
    pub cutting_seconds: f64,
    /// Total seconds including tool changes and per-operation overhead.
    pub total_seconds: f64,
    /// True only for exhaustive subset optimization of this fixed set of paths.
    pub exact_order: bool,
}

/// A sheet schedule in the corresponding layout's coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPlan {
    /// Operations grouped by placement, then by template order.
    pub operations: Vec<Operation>,
    /// Placement index for each operation.
    pub placement_indices: Vec<usize>,
    /// Ordered indices into [Self::operations].
    pub route: Route,
}

/// Fastest estimated complete job among the shortlisted layouts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobPlan {
    /// Chosen layout with stock and part identities.
    pub packing: IndexedSolution2D,
    /// Per-sheet operations in layout order.
    pub sheets: Vec<SheetPlan>,
    /// Sum of sheet durations. Sheet loading is excluded.
    pub total_seconds: f64,
    /// Number of distinct material-feasible layouts scored.
    pub candidates_scored: usize,
}

/// Input or planning failure.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CncError {
    /// Missing tools, invalid timing parameters or unrepresentable time.
    #[error("invalid CNC parameter: {0}")]
    InvalidParameter(&'static str),
    /// An operation or a prerequisite cannot be resolved.
    #[error("invalid operation {index}: {reason}")]
    InvalidOperation {
        /// Operation index within its input list.
        index: usize,
        /// Rejected field or constraint.
        reason: &'static str,
    },
    /// Operation dependencies contain a cycle.
    #[error("cyclic CNC operation dependencies")]
    Cycle,
    /// No complete layout satisfied the material limits within the search budget.
    #[error("no complete layout found within the material and search limits")]
    NoLayout,
    /// Source validation or solver failure.
    #[error(transparent)]
    Packing(#[from] crate::BinPackingError),
}

impl Machine {
    fn validate(&self) -> Result<(), CncError> {
        if self.tools.is_empty()
            || self.tools.iter().any(|t| !t.feed_per_minute.is_finite() || t.feed_per_minute <= 0.)
        {
            return Err(CncError::InvalidParameter("tool feed"));
        }
        if !self.rapid_per_minute.is_finite() || self.rapid_per_minute <= 0. {
            return Err(CncError::InvalidParameter("rapid speed"));
        }
        if [self.engage_seconds, self.change_seconds].iter().any(|&v| !v.is_finite() || v < 0.) {
            return Err(CncError::InvalidParameter("overhead seconds"));
        }
        Ok(())
    }
}

fn distance(a: [u32; 2], b: [u32; 2]) -> f64 {
    f64::from(a[0].abs_diff(b[0])).hypot(f64::from(a[1].abs_diff(b[1])))
}

fn validate_operations(machine: &Machine, ops: &[Operation]) -> Result<(), CncError> {
    if ops.len() > 512 {
        return Err(CncError::InvalidParameter("maximum 512 operations"));
    }
    for (index, op) in ops.iter().enumerate() {
        let bad = |reason| CncError::InvalidOperation { index, reason };
        if op.tool >= machine.tools.len() {
            return Err(bad("tool index"));
        }
        if !op.distance.is_finite() || op.distance < distance(op.start, op.end) {
            return Err(bad("path length must cover the distance between endpoints"));
        }
        if op.after.len() > ops.len() || op.after.iter().any(|&p| p >= ops.len() || p == index) {
            return Err(bad("prerequisite index"));
        }
    }
    Ok(())
}

/// Minimize travel and tool-change time for paths on one sheet.
/// Through 14 operations the search is exact under this timing model.
/// Up to 20 operations can also be exact when prerequisites reduce the
/// state count. Otherwise improve two greedy routes with legal block moves.
///
/// # Errors
/// Rejects invalid timing, geometry, tool references, dependency cycles
/// and jobs above 512 operations.
pub fn plan_route(machine: &Machine, ops: &[Operation]) -> Result<Route, CncError> {
    plan_profiled_route(machine, ops, MotionProfile::default())
}

fn transform(part: &Placement2D, [x, y]: [u32; 2]) -> [u32; 2] {
    let (x, y) = if part.rotated { (part.width - y, x) } else { (x, y) };
    [part.x.saturating_add(x), part.y.saturating_add(y)]
}

fn schedule_layout(
    machine: &Machine,
    templates: &[Vec<Operation>],
    packing: IndexedSolution2D,
    mut profile: Option<MotionProfile>,
) -> Result<JobPlan, CncError> {
    let mut sheets = Vec::new();
    let mut total_seconds = 0.;
    for (layout, demands) in packing.solution.layouts.iter().zip(&packing.demand_indices) {
        let mut operations = Vec::new();
        let mut placement_indices = Vec::new();
        for (index, (part, &row)) in layout.placements.iter().zip(demands).enumerate() {
            let base = operations.len();
            for op in &templates[row] {
                operations.push(Operation {
                    start: transform(part, op.start),
                    end: transform(part, op.end),
                    after: op.after.iter().map(|i| base + i).collect(),
                    tool: op.tool,
                    distance: op.distance,
                });
                placement_indices.push(index);
            }
        }
        let route =
            route::schedule(&Timing::new(machine, profile.unwrap_or_default())?, &operations)?;
        if let Some(p) = &mut profile
            && let Some(&last) = route.order.last()
        {
            p.mounted_tool = Some(operations[last].tool);
        }
        total_seconds += route.total_seconds;
        sheets.push(SheetPlan { operations, placement_indices, route });
    }
    if !total_seconds.is_finite() {
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    Ok(JobPlan { packing, sheets, total_seconds, candidates_scored: 1 })
}

/// Rank complete layouts by estimated time, then by ordinary packing quality.
/// Supply one nonempty operation list per demand row. A rotated placement
/// turns the template clockwise in sheet coordinates (positive Y down).
/// The uniform baseline uses the largest required clearance. For mixed tools
/// the shortlist can also include pairwise spacing, subject to the same
/// material limits. Stock kerf is always a minimum gap.
///
/// # Errors
/// Rejects invalid paths or source rows, edge overhang, more than 512 total
/// operations, or a search that yields no complete layout within the limits.
pub fn solve_cnc(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
) -> Result<JobPlan, CncError> {
    solve_cnc_profiled(problem, options, limits, machine, templates, None)
}

/// Rank complete jobs with measured motion and loading costs. An explicit
/// profile carries the last tool to the next sheet. Each sheet starts at home.
///
/// # Errors
/// As for [solve_cnc], including invalid timing parameters.
pub fn solve_cnc_profiled(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
    profile: Option<MotionProfile>,
) -> Result<JobPlan, CncError> {
    rank_layouts(problem, options, limits, machine, templates, profile, Selection::Overall)?
        .pop()
        .ok_or(CncError::NoLayout)
}

/// Return the fastest scheduled candidate at each sheet count, fewest first.
/// Only explicit material ceilings apply. The solve budget still bounds the
/// shortlist and each route uses the same timing model as [solve_cnc_profiled].
///
/// # Errors
/// As for [solve_cnc_profiled].
pub fn solve_cnc_by_sheet_count(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
    profile: Option<MotionProfile>,
) -> Result<Vec<JobPlan>, CncError> {
    rank_layouts(problem, options, limits, machine, templates, profile, Selection::BySheetCount)
}

fn rank_layouts(
    problem: TwoDProblem,
    options: TwoDOptions,
    limits: &CandidateOptions2D,
    machine: &Machine,
    templates: &[Vec<Operation>],
    profile: Option<MotionProfile>,
    selection: Selection,
) -> Result<Vec<JobPlan>, CncError> {
    Timing::new(machine, profile.unwrap_or_default())?;
    if templates.len() != problem.demands.len() {
        return Err(CncError::InvalidParameter("one template per demand"));
    }
    let mut count = 0usize;
    let mut gaps = Vec::with_capacity(templates.len());
    for (demand, ops) in problem.demands.iter().zip(templates) {
        count = count.saturating_add(demand.quantity.saturating_mul(ops.len()));
        if ops.is_empty() || count > 512 {
            return Err(CncError::InvalidParameter(
                "expected 1 to 512 total operations and nonempty templates",
            ));
        }
        validate_operations(machine, ops)?;
        let mut clearance = 0;
        for (index, op) in ops.iter().enumerate() {
            if [op.start, op.end].iter().any(|p| p[0] > demand.width || p[1] > demand.height) {
                return Err(CncError::InvalidOperation {
                    index,
                    reason: "endpoint outside source part",
                });
            }
            clearance = clearance.max(machine.tools[op.tool].clearance);
        }
        gaps.push(Clearance2D::uniform(clearance));
    }
    if problem.sheets.iter().any(|s| s.edge_kerf_relief) {
        return Err(CncError::InvalidParameter("CNC requires physical stock bounds"));
    }
    let candidates =
        solve_2d_clearance_candidates(&problem, options, &selection.limits(limits), &gaps)?;
    let scored = candidates.len();
    if scored == 0 {
        return Err(CncError::NoLayout);
    }
    let mut best = std::collections::BTreeMap::<usize, JobPlan>::new();
    for candidate in candidates {
        let mut plan = schedule_layout(machine, templates, candidate, profile)?;
        plan.candidates_scored = scored;
        let key = selection.group(plan.packing.solution.sheet_count);
        if best.get(&key).is_none_or(|b| {
            plan.total_seconds < b.total_seconds
                || (plan.total_seconds == b.total_seconds
                    && plan.packing.solution.is_better_than(&b.packing.solution))
        }) {
            best.insert(key, plan);
        }
    }
    Ok(best.into_values().collect())
}

#[cfg(feature = "irregular")]
mod nested;
#[cfg(feature = "irregular")]
pub use nested::*;
