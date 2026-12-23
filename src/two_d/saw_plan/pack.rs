//! Candidate layouts, with a fallback that never strands a narrow margin.
use super::*;
use crate::two_d::reuse::remaining;
use crate::two_d::{
    CandidateOptions2D, IndexedSolution2D, Placement2D, RectDemand2D, TwoDOptions, TwoDProblem,
    visit_2d_candidates,
};
use std::cmp::Ordering;

/// Visit packed layouts. The packing solver may leave a strip narrower than the
/// blade beside a part, or use edge relief to hang a part over the stock. No saw
/// can cut either one. If the visitor schedules none of its layouts, continue
/// with layouts that are built from saw cuts.
///
/// The visitor reports whether any schedule exists so far, and whether to stop.
/// A stop without a schedule still leaves one attempt at a sawn layout.
pub(super) fn visit_layouts(
    problem: &TwoDProblem,
    packing: TwoDOptions,
    limits: &CandidateOptions2D,
    mut visitor: impl FnMut(IndexedSolution2D) -> (bool, ControlFlow<()>),
) -> Result<(), SawPlanError2D> {
    let mut found = false;
    let min_usable_side = packing.min_usable_side;
    visit_2d_candidates(problem, packing, limits, |candidate| {
        let (scheduled, flow) = visitor(candidate);
        found = scheduled;
        flow
    })
    .map_err(SawPlanError2D::Accounting)?;
    if !found {
        for layout in sawn_layouts(problem, limits, min_usable_side) {
            if visitor(layout).1.is_break() {
                break;
            }
        }
    }
    Ok(())
}

type Order = fn(&RectDemand2D) -> (u64, u64);
const ORDERS: [Order; 4] = [
    |d| (u64::from(d.width) * u64::from(d.height), 0),
    |d| (d.width.max(d.height).into(), d.width.min(d.height).into()),
    |d| (d.height.into(), d.width.into()),
    |d| (d.width.into(), d.height.into()),
];

#[derive(Clone, Copy)]
enum FirstCut {
    Vertical,
    Horizontal,
    LongerLeftover,
}

// The cheapest layouts among a few deterministic trials, best first.
fn sawn_layouts(
    problem: &TwoDProblem,
    limits: &CandidateOptions2D,
    min_usable_side: u32,
) -> Vec<IndexedSolution2D> {
    let quantity = problem.demands.iter().map(|d| d.quantity).sum::<usize>();
    if quantity > geometry::MAX_PLACEMENTS {
        return Vec::new();
    }
    let mut found: Vec<IndexedSolution2D> = Vec::new();
    for order in ORDERS {
        for first in [FirstCut::LongerLeftover, FirstCut::Vertical, FirstCut::Horizontal] {
            let Some((job, mut solution)) = saw_down(problem, order, first)
                .and_then(|job| canonicalize(job, min_usable_side).ok())
            else {
                continue;
            };
            solution.algorithm = "sawn_guillotine".into();
            let within = |s: &crate::two_d::TwoDSolution| {
                limits.max_sheet_count.is_none_or(|n| s.sheet_count <= n)
                    && limits.max_material_cost.is_none_or(|cost| s.total_cost <= cost)
                    && limits.max_waste_area.is_none_or(|area| s.total_waste_area <= area)
            };
            if within(&solution) && found.iter().all(|old| old.solution.layouts != solution.layouts)
            {
                found.push(IndexedSolution2D {
                    copy_indices: copies(problem, &job.demand_indices),
                    stock_indices: job.stock_indices,
                    demand_indices: job.demand_indices,
                    unplaced_indices: Vec::new(),
                    solution,
                });
            }
        }
    }
    let rank = |a: &IndexedSolution2D, b: &IndexedSolution2D| -> Ordering {
        let (a, b) = (&a.solution, &b.solution);
        a.total_cost.total_cmp(&b.total_cost).then_with(|| a.sheet_count.cmp(&b.sheet_count))
    };
    found.sort_by(rank);
    // Fewer cuts never justify more material unless the caller set a ceiling.
    if limits.max_sheet_count.is_none()
        && let Some(best) = found.first().cloned()
    {
        found.retain(|c| rank(c, &best).is_eq());
    }
    found
}

fn copies(problem: &TwoDProblem, demands: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut used = vec![0; problem.demands.len()];
    let mut copy = |&row: &usize| {
        used[row] += 1;
        used[row] - 1
    };
    demands.iter().map(|rows| rows.iter().map(&mut copy).collect()).collect()
}

// Place each part in the corner of a free piece, then free it with at most two
// cuts. Every leftover is either gone or at least as wide as the blade, so the
// cuts form a physical saw plan by construction.
fn saw_down(problem: &TwoDProblem, order: Order, first: FirstCut) -> Option<SawJob2D> {
    let mut job = SawJob2D {
        problem: problem.clone(),
        layouts: Vec::new(),
        stock_indices: Vec::new(),
        demand_indices: Vec::new(),
    };
    let mut stock_left: Vec<_> =
        problem.sheets.iter().map(|s| s.quantity.unwrap_or(usize::MAX)).collect();
    let mut free: Vec<WorkpieceId2D> = Vec::new();
    let mut rows: Vec<_> = (0..problem.demands.len()).collect();
    rows.sort_by_key(|&row| std::cmp::Reverse(order(&problem.demands[row])));
    for row in rows {
        let demand = &problem.demands[row];
        // Width, height and leftovers of the snuggest legal orientation.
        let fit = |bounds: SawRect2D, stock: usize| {
            let stock = &problem.sheets[stock];
            let turned = demand.can_rotate && demand.width != demand.height;
            [(demand.width, demand.height, false), (demand.height, demand.width, true)]
                .into_iter()
                .filter(|&(_, _, rotated)| !rotated || turned)
                .filter_map(|(w, h, rotated)| {
                    let right = remaining(bounds.width, w, stock.kerf, stock.edge_kerf_relief)?;
                    let below = remaining(bounds.height, h, stock.kerf, stock.edge_kerf_relief)?;
                    Some((right.min(below), right.max(below), rotated, w, h, right, below))
                })
                .min()
        };
        for _ in 0..demand.quantity {
            let best = free
                .iter()
                .enumerate()
                .filter_map(|(i, p)| Some((fit(p.bounds, job.stock_indices[p.sheet_index])?, i)))
                .min();
            let (choice, piece) = if let Some((choice, i)) = best {
                (choice, free.swap_remove(i))
            } else {
                let price = |i: usize| {
                    let s = &problem.sheets[i];
                    s.cost / (f64::from(s.width) * f64::from(s.height))
                };
                let (choice, stock) = (0..problem.sheets.len())
                    .filter(|&i| stock_left[i] > 0)
                    .filter_map(|i| {
                        let s = &problem.sheets[i];
                        let bounds = SawRect2D { x: 0, y: 0, width: s.width, height: s.height };
                        Some((fit(bounds, i)?, i))
                    })
                    .min_by(|a, b| price(a.1).total_cmp(&price(b.1)))?;
                stock_left[stock] -= 1;
                let s = &problem.sheets[stock];
                job.stock_indices.push(stock);
                job.demand_indices.push(Vec::new());
                job.layouts.push(SawLayout2D {
                    width: s.width,
                    height: s.height,
                    placements: Vec::new(),
                });
                let bounds = SawRect2D { x: 0, y: 0, width: s.width, height: s.height };
                (choice, WorkpieceId2D { sheet_index: job.layouts.len() - 1, bounds })
            };
            let (_, _, rotated, width, height, right, below) = choice;
            let WorkpieceId2D { sheet_index, bounds } = piece;
            job.demand_indices[sheet_index].push(row);
            job.layouts[sheet_index].placements.push(Placement2D {
                name: demand.name.clone(),
                x: bounds.x,
                y: bounds.y,
                width,
                height,
                rotated,
            });
            let vertical = match first {
                FirstCut::Vertical => true,
                FirstCut::Horizontal => false,
                FirstCut::LongerLeftover => right >= below,
            };
            // The first cut spans the piece. The second only spans its part.
            let beside = SawRect2D {
                x: bounds.x + (bounds.width - right),
                width: right,
                height: if vertical { bounds.height } else { height },
                ..bounds
            };
            let under = SawRect2D {
                y: bounds.y + (bounds.height - below),
                height: below,
                width: if vertical { width } else { bounds.width },
                ..bounds
            };
            free.extend(
                [beside, under]
                    .into_iter()
                    .filter(|b| b.width > 0 && b.height > 0)
                    .map(|bounds| WorkpieceId2D { sheet_index, bounds }),
            );
        }
    }
    Some(job)
}
