//! Opt-in workpiece-aware table/panel saw scheduling.
//!
//! Use [`plan_saw_cuts`] with explicit stock and demand provenance. Legacy
//! [`super::cut_plan::plan_cuts`] remains unchanged. See `docs/two-d/saw-planner.md`
//! for machine assumptions, candidate-search scope and Subchecker migration.

use std::ops::ControlFlow;

mod geometry;
mod model;
mod pack;
mod search;
mod workshop;
pub use workshop::*;

pub use model::*;
use pack::visit_layouts;

impl SawJob2D {
    /// Carry explicit source identity from the packing solver into a saw job.
    /// Planning checks every row, quantity, rotation and stock selection.
    pub fn from_indexed(problem: &super::TwoDProblem, indexed: &super::IndexedSolution2D) -> Self {
        Self {
            problem: problem.clone(),
            layouts: indexed.solution.layouts.iter().map(SawLayout2D::from).collect(),
            stock_indices: indexed.stock_indices.clone(),
            demand_indices: indexed.demand_indices.clone(),
        }
    }
}

/// Build a physical job schedule for existing layouts without changing packing.
///
/// Initial accessory setups are counted and scored separately from subsequent
/// changes. Machine state survives rotations, workpiece loading and sheet changes.
/// Sheet views reference this job and must not be executed independently.
///
/// # Errors
/// Returns [`SawPlanError2D`] for invalid mappings, dimensions, overlaps, rotation
/// violations, unsupported options, non-guillotine geometry or baseline exhaustion.
/// Original problem constraints are validated before geometry or search.
pub fn plan_saw_cuts(
    job: &SawJob2D,
    options: &SawPlanOptions2D,
) -> Result<SawPlan2D, SawPlanError2D> {
    geometry::validate(job, options)?;
    search::plan(job, options)
}

/// Canonical packing metrics and a physically validated plan, sharing layout order.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EvaluatedSawLayout2D {
    /// Canonical original-unit solution; labels come from explicit provenance.
    pub solution: crate::two_d::TwoDSolution,
    /// Physical schedule whose indices refer to the returned solution.
    pub plan: SawPlan2D,
    /// Source stock indices in returned layout order.
    pub stock_indices: Vec<usize>,
    /// Source demand indices in returned layout and placement order.
    pub demand_indices: Vec<Vec<usize>>,
}
// Restore labels from provenance and match the packing solver's sheet order.
fn canonicalize(
    mut canonical: SawJob2D,
    min_usable_side: u32,
) -> Result<(SawJob2D, crate::two_d::TwoDSolution), SawPlanError2D> {
    for (layout, demands) in canonical.layouts.iter_mut().zip(&canonical.demand_indices) {
        for (placement, &demand) in layout.placements.iter_mut().zip(demands) {
            placement.name.clone_from(&canonical.problem.demands[demand].name);
        }
    }
    // Keep provenance with geometry through exactly the canonical stable ordering.
    let mut rows: Vec<_> = canonical
        .layouts
        .into_iter()
        .zip(canonical.stock_indices)
        .zip(canonical.demand_indices)
        .collect();
    let area = |l: &SawLayout2D| {
        l.placements.iter().map(|p| u64::from(p.width) * u64::from(p.height)).sum::<u64>()
    };
    rows.sort_by(|((a, sa), _), ((b, sb), _)| {
        area(b).cmp(&area(a)).then_with(|| {
            canonical.problem.sheets[*sa].name.cmp(&canonical.problem.sheets[*sb].name)
        })
    });
    canonical.layouts = Vec::with_capacity(rows.len());
    canonical.stock_indices = Vec::with_capacity(rows.len());
    canonical.demand_indices = Vec::with_capacity(rows.len());
    for ((layout, stock), demands) in rows {
        canonical.layouts.push(layout);
        canonical.stock_indices.push(stock);
        canonical.demand_indices.push(demands);
    }
    let inputs = canonical
        .layouts
        .iter()
        .zip(&canonical.stock_indices)
        .zip(&canonical.demand_indices)
        .map(|((layout, &stock_index), demands)| super::geometry::IndexedLayout2D {
            stock_index,
            placements: demands.iter().copied().zip(layout.placements.iter().cloned()).collect(),
        })
        .collect();
    let solution = super::geometry::evaluate_layouts(&canonical.problem, inputs, min_usable_side)
        .map_err(SawPlanError2D::Accounting)?;
    Ok((canonical, solution))
}

/// Evaluate external layouts, canonicalizing labels through explicit indices.
/// Partial jobs report grouped remaining demand counts without expansion.
/// Uses `options.min_usable_side` for canonical drop metrics. Physical edge trim
/// permission comes from each source stock's `edge_kerf_relief`; finished parts
/// must always fit physical stock. Returned plan indices match solution order.
///
/// # Errors
/// Returns structured mapping, geometry, option, planning or metric overflow errors.
pub fn evaluate_saw_layouts(
    job: &SawJob2D,
    options: &SawPlanOptions2D,
) -> Result<EvaluatedSawLayout2D, SawPlanError2D> {
    geometry::validate(job, options)?;
    let (canonical, solution) = canonicalize(job.clone(), options.min_usable_side)?;
    let plan = search::plan(&canonical, options)?;
    Ok(EvaluatedSawLayout2D {
        solution,
        plan,
        stock_indices: canonical.stock_indices,
        demand_indices: canonical.demand_indices,
    })
}

/// Compare physical saw schedules across complete, material-capped layouts.
/// Each candidate must pass the same checks as [plan_saw_cuts]. The configured
/// saw objective ranks feasible jobs, with normal packing quality breaking ties.
/// The packing search is restricted to through-cut layouts. If none can be cut
/// physically, layouts built directly from saw cuts are tried instead.
///
/// # Errors
/// Returns input and search errors, [SawPlanError2D::NoLayout] for an empty
/// shortlist or the first scheduling failure if all candidates are rejected.
pub fn solve_saw(
    problem: &super::TwoDProblem,
    mut packing: super::TwoDOptions,
    limits: &super::CandidateOptions2D,
    options: &SawPlanOptions2D,
) -> Result<EvaluatedSawLayout2D, SawPlanError2D> {
    options.validate()?;
    packing.guillotine_required = true;
    packing.min_usable_side = options.min_usable_side;
    let mut best: Option<EvaluatedSawLayout2D> = None;
    let mut failure = None;
    visit_layouts(problem, packing, limits, |candidate| {
        let job = SawJob2D::from_indexed(problem, &candidate);
        let plan = match plan_saw_cuts(&job, options) {
            Ok(plan) => plan,
            Err(error) => {
                failure.get_or_insert(error);
                return (best.is_some(), ControlFlow::Continue(()));
            }
        };
        if best.as_ref().is_none_or(|b| {
            let rank = search::compare_counts(plan.counts, b.plan.counts, options);
            rank.is_lt() || (rank.is_eq() && candidate.solution.is_better_than(&b.solution))
        }) {
            best = Some(EvaluatedSawLayout2D {
                solution: candidate.solution,
                plan,
                stock_indices: candidate.stock_indices,
                demand_indices: candidate.demand_indices,
            });
        }
        (true, ControlFlow::Continue(()))
    })?;
    best.ok_or_else(|| failure.unwrap_or(SawPlanError2D::NoLayout))
}
