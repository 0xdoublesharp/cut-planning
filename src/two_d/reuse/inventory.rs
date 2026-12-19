use super::*;
use crate::two_d::{
    RectDemand2D, Sheet2D,
    saw_plan::{SawPlanError2D, WorkshopOptions, WorkshopPlan, solve_workshop},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

// A persisted remnant carries no permission to overhang its edges.
const REMNANT_EDGE_RELIEF: bool = false;

/// Grain direction in the original stock coordinate frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    /// No grain constraint.
    None,
    /// Parallel to width.
    X,
    /// Parallel to height.
    Y,
}

/// Exact match required for reuse. Demand rotation permissions still apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    /// Shop-specific material and finish code.
    pub grade: String,
    /// Thickness in input units.
    pub thickness: u32,
    /// Registered grain axis.
    pub grain: Grain,
}

/// A single physical rectangle. Preserve the ID between jobs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remnant {
    /// Unique, never recycled within an inventory.
    pub id: u32,
    /// Original sheet properties.
    pub material: Material,
    /// Extent along X.
    pub width: u32,
    /// Extent along Y.
    pub height: u32,
}

/// One material lot. The supplied fresh stock and demand belong to this lot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryOrder {
    /// Only matching remnants can enter this order.
    pub material: Material,
    /// Kerf on both fresh and recovered stock.
    pub kerf: u32,
    /// Available physical inventory, including unmatched lots.
    pub available: Vec<Remnant>,
    /// First unused ID, strictly above all existing IDs.
    pub next_id: u32,
    /// Optional future demand scored against newly separated drops.
    #[serde(default)]
    pub forecast: ReuseForecast2D,
}

/// Proposed inventory transaction. Persist only if this schedule is adopted.
#[derive(Debug, Serialize)]
pub struct InventoryPlan {
    /// Selected job.
    pub workshop: WorkshopPlan,
    /// Combined stock list referenced by the job.
    pub stocks: Vec<Sheet2D>,
    /// IDs retired from the input snapshot.
    pub consumed: Vec<u32>,
    /// Inventory after consumption and recovery, in insertion order.
    pub available: Vec<Remnant>,
    /// Next unused ID.
    pub next_id: u32,
    /// Allocation on newly recovered pieces in the same order they were appended.
    pub forecast: ReuseEvaluation2D,
}

fn fits_orientation(pw: u32, ph: u32, width: u32, height: u32, kerf: u32) -> bool {
    remaining(width, pw, kerf, REMNANT_EDGE_RELIEF).is_some()
        && remaining(height, ph, kerf, REMNANT_EDGE_RELIEF).is_some()
}

fn fits(d: &RectDemand2D, width: u32, height: u32, kerf: u32) -> bool {
    fits_orientation(d.width, d.height, width, height, kerf)
        || d.can_rotate && fits_orientation(d.height, d.width, width, height, kerf)
}

fn has_ambiguous_orientation(d: &RectDemand2D, width: u32, height: u32, kerf: u32) -> bool {
    let check = |pw, ph| {
        fits_orientation(pw, ph, width, height, 0) && !fits_orientation(pw, ph, width, height, kerf)
    };
    check(d.width, d.height) || d.can_rotate && check(d.height, d.width)
}

// A remnant can fit a small demand but strand a sub-kerf trim on a larger
// one. On physical failure retry once without ambiguous rows. Zero quantities
// preserve the stock indices in the returned plan.
fn schedule(
    lot: &TwoDProblem,
    fresh: usize,
    options: &WorkshopOptions,
) -> Result<WorkshopPlan, SawPlanError2D> {
    let result = solve_workshop(lot, TwoDOptions::default(), options);
    if !matches!(
        result,
        Err(SawPlanError2D::NonGuillotine { .. }
            | SawPlanError2D::NoLayout
            | SawPlanError2D::BaselineLimit { .. })
    ) {
        return result;
    }
    let mut retry = lot.clone();
    let mut changed = false;
    for stock in &mut retry.sheets[fresh..] {
        let (w, h) = (stock.width, stock.height);
        if lot.demands.iter().any(|d| has_ambiguous_orientation(d, w, h, stock.kerf)) {
            stock.quantity = Some(0);
            changed = true;
        }
    }
    if changed {
        solve_workshop(&retry, TwoDOptions::default(), options).or(result)
    } else {
        result
    }
}

/// Prefer an all-remnant plan over purchasing fresh stock, subject to explicit
/// material and workshop limits. Identical sizes share one stock row and are
/// consumed in input order. Up to 32 stock types are searched, including fresh
/// stock. On larger racks, prioritize the tightest fit for each demand
/// before filling the remaining slots with other low-waste sizes.
/// Recover only terminal waste from the chosen physical plan. Forecasts do
/// not consume stock. Persist the returned snapshot atomically in the caller.
///
/// # Errors
/// Rejects ambiguous IDs, incompatible kerfs, invalid forecasts or no feasible job.
pub fn solve_with_inventory(
    source: &TwoDProblem,
    order: &InventoryOrder,
    options: &WorkshopOptions,
) -> Result<InventoryPlan, ReuseError2D> {
    let settings = ReuseOptions2D::default();
    validate(&order.forecast, &settings)?;
    let mut ids = BTreeSet::new();
    let valid = |m: &Material| m.thickness > 0 && !m.grade.trim().is_empty();
    if !valid(&order.material)
        || source.sheets.iter().any(|s| s.kerf != order.kerf)
        || order.available.iter().any(|r| {
            !ids.insert(r.id)
                || r.id >= order.next_id
                || !valid(&r.material)
                || r.width == 0
                || r.height == 0
        })
    {
        return Err(ReuseError2D::InvalidOption { field: "inventory" });
    }
    let mut groups = BTreeMap::<_, VecDeque<u32>>::new();
    for r in &order.available {
        if r.material != order.material || r.width.min(r.height) <= order.kerf.saturating_mul(2) {
            continue;
        }
        let largest = source
            .demands
            .iter()
            .filter(|d| fits(d, r.width, r.height, order.kerf))
            .map(|d| u64::from(d.width) * u64::from(d.height))
            .max();
        if let Some(area) = largest {
            let spare = u64::from(r.width) * u64::from(r.height) - area;
            groups.entry((spare, r.width, r.height)).or_default().push_back(r.id);
        }
    }

    let fresh = source.sheets.len();
    let slots = 32usize.saturating_sub(fresh);
    let mut groups: Vec<_> = groups.into_iter().collect();
    if groups.len() > slots && slots > 0 {
        // Many near-identical sizes for one part can crowd out the only
        // usable piece for another. Preserve the spare-area order within ties.
        let preferred: BTreeSet<_> = source
            .demands
            .iter()
            .filter_map(|d| {
                groups
                    .iter()
                    .map(|(key, _)| *key)
                    .filter(|&(_, w, h)| fits(d, w, h, order.kerf))
                    .min_by_key(|&(_, w, h)| u64::from(w) * u64::from(h))
            })
            .collect();
        groups.sort_by_key(|(key, _)| !preferred.contains(key));
    }
    let mut problem = source.clone();
    let mut selected = Vec::new();
    for ((_, width, height), ids) in groups.into_iter().take(slots) {
        problem.sheets.push(Sheet2D {
            name: format!("R{}", ids[0]),
            width,
            height,
            kerf: order.kerf,
            cost: 0.,
            quantity: Some(ids.len()),
            edge_kerf_relief: REMNANT_EDGE_RELIEF,
        });
        selected.push(ids);
    }
    // Give recovered stock its own baseline so a single new sheet cannot
    // price two free pieces out of the search. Keep row indices unchanged.
    let free = if !selected.is_empty() && source.sheets.iter().any(|s| s.cost > 0.) {
        let mut recovered = problem.clone();
        for stock in &mut recovered.sheets[..fresh] {
            if stock.cost > 0. {
                stock.quantity = Some(0);
            }
        }
        schedule(&recovered, fresh, options).ok()
    } else {
        None
    };
    let workshop = match free {
        Some(plan) => plan,
        None => schedule(&problem, fresh, options)?,
    };
    let result = &workshop.best;
    let mut consumed = Vec::new();
    for &index in &result.stock_indices {
        if let Some(row) = index.checked_sub(fresh) {
            consumed.push(
                selected[row]
                    .pop_front()
                    .ok_or(ReuseError2D::InvalidOption { field: "remnant exhausted" })?,
            );
        }
    }
    let consumed_set: BTreeSet<u32> = consumed.iter().copied().collect();
    let mut available: Vec<_> =
        order.available.iter().filter(|r| !consumed_set.contains(&r.id)).cloned().collect();
    let mut next_id = order.next_id;
    let mut drops = Vec::new();
    for piece in result.plan.workpieces.iter().filter(|p| p.usable_offcut) {
        let b = piece.id.bounds;
        if b.width.min(b.height) <= order.kerf.saturating_mul(2) {
            continue;
        }
        available.push(Remnant {
            id: next_id,
            material: order.material.clone(),
            width: b.width,
            height: b.height,
        });
        next_id = next_id
            .checked_add(1)
            .ok_or(ReuseError2D::InvalidOption { field: "next_id overflow" })?;
        drops.push(RecoverableOffcut2D {
            workpiece: piece.id,
            stock_index: result.stock_indices[piece.id.sheet_index],
            kerf: order.kerf,
        });
    }
    let forecast = allocate(drops, &order.forecast, &settings, |_| REMNANT_EDGE_RELIEF)?;
    Ok(InventoryPlan { workshop, stocks: problem.sheets, consumed, available, next_id, forecast })
}
