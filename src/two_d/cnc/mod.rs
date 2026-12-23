//! Tool-aware sequencing for one sheet and material-constrained layout selection.
//!
//! Lengths use the same units as the packing job. Rates are units per minute,
//! times are seconds. Operations summarize paths supplied by the caller.
//! No controller code, stock holding or cutter compensation is inferred.

mod contours;
mod jobs;
pub use jobs::*;
#[cfg(feature = "irregular")]
mod precision;
#[cfg(feature = "irregular")]
pub use precision::*;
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
    /// Sum of sheet durations including any configured load time.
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
    /// Every material-feasible candidate exceeded a sheet budget.
    #[error("all CNC candidates exceeded sheet capacity: {0:?}")]
    SheetCapacity(Vec<SheetRejection>),
    /// Collecting all results would exceed the configured output budget.
    #[error(
        "CNC output exceeds collector budget ({0} operations, {1} prerequisites). Use start_cnc or increase the output budget"
    )]
    OutputBudget(u64, u64),
    /// A caller cancelled the session.
    #[error("CNC session cancelled")]
    Cancelled,
    /// Geometry cannot be represented within the requested precision.
    #[error("invalid CNC geometry: {0}")]
    Geometry(String),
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

// Squares of 32-bit deltas cannot overflow. Unlike hypot, sqrt is exactly
// rounded on every target, so native and WebAssembly routes agree.
fn distance(a: [u32; 2], b: [u32; 2]) -> f64 {
    let [dx, dy] = [0, 1].map(|i| f64::from(a[i].abs_diff(b[i])));
    (dx * dx + dy * dy).sqrt()
}

const MAX_OPERATIONS: usize = 250_000;
const MAX_DEPENDENCIES: usize = 4_000_000;

// The same sheet budget applies to explicit prerequisites and edges
// discovered while resolving parts nested in pockets.
fn check_dependencies(count: usize) -> Result<(), CncError> {
    if count > MAX_DEPENDENCIES {
        return Err(CncError::InvalidParameter("sheet dependency budget"));
    }
    Ok(())
}

fn validate_operations(machine: &Machine, ops: &[Operation]) -> Result<(), CncError> {
    if ops.len() > MAX_OPERATIONS {
        return Err(CncError::InvalidParameter("maximum 250000 operations per sheet"));
    }
    check_dependencies(ops.iter().map(|op| op.after.len()).sum())?;
    for (index, op) in ops.iter().enumerate() {
        let bad = |reason| CncError::InvalidOperation { index, reason };
        if op.tool >= machine.tools.len() {
            return Err(bad("tool index"));
        }
        // Callers often derive a straight path from Math.hypot or a sum of short
        // segments. Those can round just below the chord computed here.
        let chord = distance(op.start, op.end);
        if !op.distance.is_finite() || op.distance < chord - chord * 1e-9 {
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
/// state count. Otherwise refine two greedy routes with legal block moves
/// and reversals under a fixed work limit. Above 512 operations the greedy
/// routes use a spatial index.
///
/// # Errors
/// Rejects invalid timing, geometry, tool references, dependency cycles
/// and jobs above 250,000 operations or 4,000,000 prerequisites.
pub fn plan_route(machine: &Machine, ops: &[Operation]) -> Result<Route, CncError> {
    plan_profiled_route(machine, ops, MotionProfile::default())
}

fn transform(part: &Placement2D, [x, y]: [u32; 2]) -> [u32; 2] {
    let (x, y) = if part.rotated { (part.width - y, x) } else { (x, y) };
    [part.x.saturating_add(x), part.y.saturating_add(y)]
}

/// Rank complete layouts by estimated time, then by ordinary packing quality.
/// Supply one nonempty operation list per demand row. A rotated placement
/// turns the template clockwise in sheet coordinates (positive Y down).
/// The uniform baseline uses the largest required clearance. For mixed tools
/// the shortlist can also include pairwise spacing, subject to the same
/// material limits. Stock kerf is always a minimum gap.
///
/// # Errors
/// Rejects invalid paths, edge overhang, no schedulable layout or output
/// above the default [CncOptions] collection budgets. For large jobs see [start_cnc].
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
    solve_cnc_with_options(
        problem,
        options,
        limits,
        machine,
        templates,
        profile,
        CncOptions::default(),
    )
    .map(|ranked| ranked.plan)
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
    solve_cnc_by_sheet_count_with_options(
        problem,
        options,
        limits,
        machine,
        templates,
        profile,
        CncOptions::default(),
    )
    .map(|plans| plans.into_iter().map(|ranked| ranked.plan).collect())
}

#[cfg(feature = "irregular")]
mod nested;
#[cfg(feature = "irregular")]
pub use nested::*;
