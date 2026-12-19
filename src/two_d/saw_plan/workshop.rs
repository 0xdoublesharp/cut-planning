//! Plywood layout selection, physical staging and numbered workpiece guides.
use super::*;
use crate::two_d::{
    CandidateOptions2D, Selection, TwoDOptions, TwoDProblem, TwoDSolution, lower_bound_2d,
    visit_2d_candidates,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::ControlFlow,
};

/// Maximum reachable setting on each accessory. None leaves it unrestricted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StopLimits {
    /// Table-saw rip fence.
    pub rip_fence: Option<u32>,
    /// Independent crosscut sled stop.
    pub crosscut_stop: Option<u32>,
    /// Panel-saw shared stop.
    pub panel_stop: Option<u32>,
}

/// Bounds on the number of alternatives and the workspace they can occupy.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkshopOptions {
    /// Objective and search effort per schedule. Both batching modes are considered.
    pub saw: SawPlanOptions2D,
    /// Maximum setting on each accessory.
    pub stops: StopLimits,
    /// Total packing trials and material limits.
    pub limits: CandidateOptions2D,
    /// Maximum distinct layouts to schedule, 1 to 64.
    pub max_layouts: usize,
    /// Sheets between first and last pass, including the current sheet. One disables batching.
    pub max_open_sheets: usize,
    /// Separated pieces still waiting for further cuts, including the next piece to load.
    pub max_staged_pieces: usize,
}
impl Default for WorkshopOptions {
    fn default() -> Self {
        Self {
            saw: SawPlanOptions2D { objective: SawObjective2D::FewestCuts, ..Default::default() },
            limits: Default::default(),
            stops: StopLimits::default(),
            max_layouts: 16,
            max_open_sheets: 2,
            max_staged_pieces: 512,
        }
    }
}

/// A physical piece in the guide. Passes and sheet labels are one-based.
#[derive(Debug, Clone, Serialize)]
pub struct GuidePiece {
    /// S1 is stock. 3A and 3B come from pass 3, in increasing coordinate order.
    pub label: String,
    /// Original coordinates for marking the piece.
    pub id: WorkpieceId2D,
    /// Follow this piece to its next pass, if any.
    pub next_pass: Option<usize>,
    /// Finished part. Use its placement index to resolve the source demand.
    pub part: Option<PartId2D>,
    /// Eligible to return to stock.
    pub usable_offcut: bool,
}

/// All handling and setup operations through the next physical blade pass.
#[derive(Debug, Clone, Serialize)]
pub struct GuideStep {
    /// One-based pass number.
    pub pass: usize,
    /// Physical cut in the complete machine schedule.
    pub operation_id: usize,
    /// Piece to load.
    pub input: GuidePiece,
    /// Jig and distance from the edge of this piece.
    pub setup: SawSetup2D,
    /// The previous setting stays active.
    pub repeat_setting: bool,
    /// New absolute orientation if a turn is needed.
    pub rotate_to: Option<u8>,
    /// Original-sheet edge of the piece to reference.
    pub reference_edge: ReferenceEdge2D,
    /// Actual blade band in sheet coordinates.
    pub kerf_region: SawRect2D,
    /// Pieces to label, finish, set aside or discard.
    pub outputs: Vec<GuidePiece>,
}

/// Measured pass rates in stock units per minute and fixed costs in seconds.
/// Vertical and horizontal refer to the original sheet axes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SawTiming {
    /// Feed parallel to the sheet Y axis.
    pub vertical_per_minute: f64,
    /// Feed parallel to the sheet X axis.
    pub horizontal_per_minute: f64,
    /// Loading a fresh sheet, separate from workpiece handling.
    pub load_seconds: f64,
    /// Fixed overhead per pass, excluding travel.
    pub pass_seconds: f64,
    /// First use of each accessory.
    pub initial_setup_seconds: f64,
    /// Resetting an accessory.
    pub setup_change_seconds: f64,
    /// One workpiece rotation.
    pub rotation_seconds: f64,
    /// One handling operation.
    pub handling_seconds: f64,
}

/// Time components of the selected physical schedule.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct SawTime {
    /// Time feeding material past the blade.
    pub feed_seconds: f64,
    /// Pass overheads, handling, turns and accessory changes.
    pub action_seconds: f64,
    /// Fresh sheet loading.
    pub load_seconds: f64,
    /// Combined estimate.
    pub total_seconds: f64,
}

impl SawTiming {
    fn configure(self, saw: &mut SawPlanOptions2D) -> Result<(), SawPlanError2D> {
        if ![self.vertical_per_minute, self.horizontal_per_minute]
            .iter()
            .all(|&v| v.is_finite() && v > 0.)
            || !self.load_seconds.is_finite()
            || self.load_seconds < 0.
        {
            return Err(SawPlanError2D::InvalidOption { field: "saw timing" });
        }
        saw.objective = SawObjective2D::WeightedEffort;
        saw.weights = SawWeights2D {
            cut: self.pass_seconds,
            initial_setup: self.initial_setup_seconds,
            setup_change: self.setup_change_seconds,
            rotation: self.rotation_seconds,
            handling: self.handling_seconds,
        };
        saw.validate()
    }

    fn estimate(self, plan: &SawPlan2D, sheets: usize) -> Result<SawTime, SawPlanError2D> {
        let mut feed_seconds = 0.;
        for op in &plan.operations {
            if let SawAction2D::Cut { axis, segment, .. } = &op.action {
                let (length, rate) = match axis {
                    SawAxis2D::Vertical => {
                        (segment.from_y.abs_diff(segment.to_y), self.vertical_per_minute)
                    }
                    SawAxis2D::Horizontal => {
                        (segment.from_x.abs_diff(segment.to_x), self.horizontal_per_minute)
                    }
                };
                feed_seconds += f64::from(length) / rate * 60.;
            }
        }
        let action_seconds = plan.effort_score;
        let load_seconds = self.load_seconds * sheets as f64;
        let total_seconds = feed_seconds + action_seconds + load_seconds;
        if !total_seconds.is_finite() {
            return Err(SawPlanError2D::InvalidOption { field: "saw time overflow" });
        }
        Ok(SawTime { feed_seconds, action_seconds, load_seconds, total_seconds })
    }
}

/// One non-dominated material and workload combination.
#[derive(Debug, Clone, Serialize)]
pub struct Tradeoff {
    /// Number of stock sheets.
    pub sheets: usize,
    /// Total stock price.
    pub cost: f64,
    /// Area including kerf.
    pub waste: u64,
    /// Physical passes.
    pub cuts: usize,
    /// Initial settings plus changes.
    pub setups: usize,
    /// Weighted work including turns and handling.
    pub effort: f64,
    /// Estimated duration when a timing profile was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_seconds: Option<f64>,
    /// Simultaneously active sheets.
    pub open: usize,
    /// Peak unfinished pieces.
    pub staged: usize,
}
impl Tradeoff {
    fn no_worse(&self, b: &Self) -> bool {
        self.sheets <= b.sheets
            && self.cost <= b.cost
            && self.waste <= b.waste
            && self.cuts <= b.cuts
            && self.setups <= b.setups
            && self.effort <= b.effort
            && self.total_seconds <= b.total_seconds
            && self.open <= b.open
            && self.staged <= b.staged
    }
}

/// Selected physical job and the bounds and alternatives used to explain it.
#[derive(Debug, Clone, Serialize)]
pub struct WorkshopPlan {
    /// Best replayable schedule within both material and staging limits.
    pub best: EvaluatedSawLayout2D,
    /// Estimated duration when a timing profile was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<SawTime>,
    /// Numbered workpiece guide, in authoritative job order.
    pub steps: Vec<GuideStep>,
    /// Lower bound for these exact placements, before changing the layout.
    pub pass_lower_bound: usize,
    /// Lower bound for the whole order, independent of these placements.
    pub sheet_lower_bound: usize,
    /// Maximum concurrent sheets.
    pub peak_open_sheets: usize,
    /// Maximum unfinished pieces after a pass.
    pub peak_staged_pieces: usize,
    /// Nondominated alternatives among the feasible schedules scored.
    pub frontier: Vec<Tradeoff>,
    /// Distinct material-admissible layouts attempted.
    pub layouts_scored: usize,
    /// True when the visitor requested early return.
    pub stopped: bool,
}

/// Lower bound for a valid fixed layout with one workpiece per blade pass.
/// Each cut with parts on both sides increases occupied pieces by one.
/// Each exposed outer margin must disappear on a separate one-sided cut.
pub fn pass_lower_bound(solution: &TwoDSolution) -> usize {
    solution
        .layouts
        .iter()
        .map(|l| {
            let parts = &l.placements;
            if parts.is_empty() {
                return 0;
            }
            parts.len() - 1
                + [
                    parts.iter().all(|p| p.x > 0),
                    parts.iter().all(|p| p.y > 0),
                    parts.iter().all(|p| p.x.saturating_add(p.width) < l.width),
                    parts.iter().all(|p| p.y.saturating_add(p.height) < l.height),
                ]
                .into_iter()
                .filter(|v| *v)
                .count()
        })
        .sum()
}

fn cuts(plan: &SawPlan2D) -> impl Iterator<Item = (&SawOperation2D, &[WorkpieceId2D])> {
    plan.operations.iter().filter_map(|op| match &op.action {
        SawAction2D::Cut { children, .. } => Some((op, children.as_slice())),
        _ => None,
    })
}

fn staging(plan: &SawPlan2D) -> (usize, usize) {
    let mut remaining = vec![0; plan.sheet_views.len()];
    let mut pending = BTreeSet::new();
    for (op, _) in cuts(plan) {
        remaining[op.workpiece.sheet_index] += 1;
        pending.insert(op.workpiece);
    }
    let mut open = BTreeSet::new();
    let (mut peak, mut staged, mut waiting) = (0, 0, 0usize);
    for (op, children) in cuts(plan) {
        let sheet = op.workpiece.sheet_index;
        open.insert(sheet);
        peak = peak.max(open.len());
        remaining[sheet] -= 1;
        if remaining[sheet] == 0 {
            open.remove(&sheet);
        }
        if op.depends_on.is_some() {
            waiting -= 1;
        }
        waiting += children.iter().filter(|c| pending.contains(c)).count();
        staged = staged.max(waiting);
    }
    (peak, staged)
}

fn guide(plan: &SawPlan2D) -> Vec<GuideStep> {
    let mut pieces: BTreeMap<_, _> = plan
        .workpieces
        .iter()
        .map(|p| {
            (
                p.id,
                GuidePiece {
                    label: format!("S{}", p.id.sheet_index + 1),
                    id: p.id,
                    next_pass: None,
                    part: p.finished_part,
                    usable_offcut: p.usable_offcut,
                },
            )
        })
        .collect();
    for (i, (op, children)) in cuts(plan).enumerate() {
        let pass = i + 1;
        pieces.get_mut(&op.workpiece).expect("consumed piece").next_pass = Some(pass);
        for (child, suffix) in children.iter().zip(["A", "B"]) {
            pieces.get_mut(child).expect("cut output").label = format!("{pass}{suffix}");
        }
    }
    let (mut setting, mut rotation, mut changed) = (None, None, false);
    let mut steps = Vec::new();
    for op in &plan.operations {
        match &op.action {
            SawAction2D::Handle => (),
            SawAction2D::Rotate { quarter_turns } => rotation = Some(*quarter_turns),
            SawAction2D::Setup { setup, .. } => {
                setting = Some(*setup);
                changed = true;
            }
            SawAction2D::Cut { children, reference_edge, kerf_region, .. } => {
                steps.push(GuideStep {
                    pass: steps.len() + 1,
                    operation_id: op.id,
                    input: pieces[&op.workpiece].clone(),
                    setup: setting.expect("validated saw setting"),
                    repeat_setting: !changed,
                    rotate_to: rotation.take(),
                    reference_edge: *reference_edge,
                    kerf_region: *kerf_region,
                    outputs: children.iter().map(|id| pieces[id].clone()).collect(),
                });
                changed = false;
            }
        }
    }
    steps
}

/// Select a complete plywood job with automatic batching.
///
/// # Errors
/// Returns invalid input, planning failure or no layout within the requested limits.
pub fn solve_workshop(
    problem: &TwoDProblem,
    packing: TwoDOptions,
    options: &WorkshopOptions,
) -> Result<WorkshopPlan, SawPlanError2D> {
    search_workshop(problem, packing, options, |_| ControlFlow::Continue(()))
}

/// Visit the best feasible job after each scheduled layout. Break to return it.
///
/// # Errors
/// Same checks as [solve_workshop].
pub fn search_workshop(
    problem: &TwoDProblem,
    packing: TwoDOptions,
    o: &WorkshopOptions,
    progress: impl FnMut(&EvaluatedSawLayout2D) -> ControlFlow<()>,
) -> Result<WorkshopPlan, SawPlanError2D> {
    rank_layouts(problem, packing, o, Selection::Overall, None, progress)?
        .pop()
        .ok_or(SawPlanError2D::NoLayout)
}

/// Best feasible guide at each sheet count found, fewest sheets first.
/// Only explicit material ceilings apply. The saw objective, workspace,
/// stop limits and search budgets apply to the entire comparison. A timing
/// profile replaces effort weights with seconds per action and ranks finished
/// schedules by total time including blade travel and sheet loads.
///
/// # Errors
/// Same checks as [solve_workshop].
pub fn solve_workshop_by_sheet_count(
    problem: &TwoDProblem,
    packing: TwoDOptions,
    options: &WorkshopOptions,
    timing: Option<SawTiming>,
) -> Result<Vec<WorkshopPlan>, SawPlanError2D> {
    rank_layouts(problem, packing, options, Selection::BySheetCount, timing, |_| {
        ControlFlow::Continue(())
    })
}

fn rank_layouts(
    problem: &TwoDProblem,
    mut packing: TwoDOptions,
    o: &WorkshopOptions,
    selection: Selection,
    timing: Option<SawTiming>,
    mut progress: impl FnMut(&EvaluatedSawLayout2D) -> ControlFlow<()>,
) -> Result<Vec<WorkshopPlan>, SawPlanError2D> {
    let mut saw = o.saw;
    if let Some(profile) = timing {
        profile.configure(&mut saw)?;
    } else {
        saw.validate()?;
    }
    if !(1..=64).contains(&o.max_layouts) || o.max_open_sheets == 0 {
        return Err(SawPlanError2D::InvalidOption { field: "workshop limits" });
    }
    packing.guillotine_required = true;
    packing.min_usable_side = o.saw.min_usable_side;
    let space =
        search::Workspace { open_sheets: o.max_open_sheets, staged_pieces: o.max_staged_pieces };
    let (mut layouts_scored, mut stopped) = (0, false);
    let mut winners = BTreeMap::<usize, (EvaluatedSawLayout2D, Option<SawTime>)>::new();
    let mut failure = None;
    let mut frontier: Vec<Tradeoff> = Vec::new();
    visit_2d_candidates(problem, packing, &selection.limits(&o.limits), |c| {
        layouts_scored += 1;
        let job = SawJob2D::from_indexed(problem, &c);
        let s = &c.solution;
        for batch in [false, true] {
            if !batch && let Err(e) = geometry::validate(&job, &saw) {
                failure.get_or_insert(e);
                break;
            }
            if batch && (s.sheet_count < 2 || o.max_open_sheets == 1) {
                break;
            }
            let options = SawPlanOptions2D { batch_across_sheets: batch, ..saw };
            let planned = search::plan_with_stops(&job, &options, o.stops, space);
            let plan = match planned {
                Ok(plan) => plan,
                Err(e) => {
                    let fatal = !batch
                        && matches!(
                            e,
                            SawPlanError2D::NonGuillotine { .. }
                                | SawPlanError2D::BaselineLimit { .. }
                        );
                    failure.get_or_insert(e);
                    if fatal {
                        break;
                    }
                    continue;
                }
            };
            let (open, staged) = staging(&plan);
            if open > o.max_open_sheets || staged > o.max_staged_pieces {
                continue;
            }
            let counts = plan.counts;
            let time =
                match timing.map(|profile| profile.estimate(&plan, s.sheet_count)).transpose() {
                    Ok(estimate) => estimate,
                    Err(e) => {
                        failure.get_or_insert(e);
                        continue;
                    }
                };
            let t = Tradeoff {
                total_seconds: time.map(|t| t.total_seconds),
                sheets: s.sheet_count,
                cost: s.total_cost,
                waste: s.total_waste_area,
                cuts: counts.cuts,
                setups: counts.initial_setups + counts.setup_changes,
                effort: plan.effort_score,
                open,
                staged,
            };
            if !frontier.iter().any(|a| a.no_worse(&t)) {
                frontier.retain(|a| !t.no_worse(a));
                frontier.push(t);
            }
            let key = selection.group(s.sheet_count);
            if winners.get(&key).is_none_or(|(b, old)| {
                let rank = time
                    .zip(*old)
                    .map_or(std::cmp::Ordering::Equal, |(a, b)| {
                        a.total_seconds.total_cmp(&b.total_seconds)
                    })
                    .then_with(|| search::compare_counts(counts, b.plan.counts, &options));
                rank.is_lt()
                    || (rank.is_eq()
                        && (s.is_better_than(&b.solution)
                            || (!b.solution.is_better_than(s)
                                && (open, staged) < staging(&b.plan))))
            }) {
                winners.insert(
                    key,
                    (
                        EvaluatedSawLayout2D {
                            solution: s.clone(),
                            plan,
                            stock_indices: c.stock_indices.clone(),
                            demand_indices: c.demand_indices.clone(),
                        },
                        time,
                    ),
                );
            }
            // A single uninterrupted setting with no turns and the minimum
            // number of passes cannot improve by interleaving more sheets.
            if timing.is_none()
                && counts.cuts == pass_lower_bound(s)
                && counts.initial_setups <= 1
                && counts.setup_changes == 0
                && counts.rotations == 0
                && staged <= 1
            {
                break;
            }
        }
        stopped = winners.values().next().is_some_and(|(b, _)| progress(b).is_break());
        if stopped || layouts_scored >= o.max_layouts {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .map_err(SawPlanError2D::Accounting)?;
    if winners.is_empty() {
        return Err(failure.unwrap_or(SawPlanError2D::NoLayout));
    }
    let mut unique = problem.clone();
    for (i, s) in unique.sheets.iter_mut().enumerate() {
        s.name = i.to_string();
    }
    let sheet_lower_bound = lower_bound_2d(&unique).map_err(SawPlanError2D::Accounting)?;
    Ok(winners
        .into_values()
        .map(|(best, time)| {
            let (peak_open_sheets, peak_staged_pieces) = staging(&best.plan);
            WorkshopPlan {
                time,
                steps: guide(&best.plan),
                pass_lower_bound: pass_lower_bound(&best.solution),
                best,
                sheet_lower_bound,
                peak_open_sheets,
                peak_staged_pieces,
                frontier: frontier.clone(),
                layouts_scored,
                stopped,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frontier_entry_cannot_hide_a_worse_dimension() {
        let baseline = Tradeoff {
            sheets: 1,
            cost: 2.,
            waste: 3,
            cuts: 4,
            setups: 5,
            effort: 6.,
            total_seconds: Some(7.),
            open: 1,
            staged: 2,
        };
        assert!(baseline.no_worse(&baseline));
        for worse in [
            Tradeoff { sheets: 2, ..baseline },
            Tradeoff { cost: 3., ..baseline },
            Tradeoff { waste: 4, ..baseline },
            Tradeoff { cuts: 5, ..baseline },
            Tradeoff { setups: 6, ..baseline },
            Tradeoff { effort: 7., ..baseline },
            Tradeoff { total_seconds: Some(8.), ..baseline },
            Tradeoff { open: 2, ..baseline },
            Tradeoff { staged: 3, ..baseline },
        ] {
            assert!(baseline.no_worse(&worse));
            assert!(!worse.no_worse(&baseline));
        }
    }
}
