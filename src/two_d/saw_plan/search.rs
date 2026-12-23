use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use super::geometry::{Cut, Piece, Split, cut_candidates, split_at, splits};
use super::*;

#[derive(Clone)]
struct State {
    ready: Vec<Rc<Piece>>,
    staged: usize,
    peak_staged: usize,
    active_setup: Option<SawSetup2D>,
    used_accessories: u8,
    counts: SawCounts2D,
    trace: Option<Rc<Trace>>,
}

#[derive(Clone, Copy)]
pub(super) struct Workspace {
    pub open_sheets: usize,
    pub staged_pieces: usize,
}

impl Workspace {
    // Roots are untouched stock. Each other ready piece needs a rack slot and
    // keeps its parent sheet open until the last cut on that sheet.
    fn can_open(self, state: &State) -> bool {
        if state.staged < self.open_sheets {
            return true;
        }
        let mut sheets = 0u128; // Geometry validation caps the job at 128 sheets.
        for piece in state.ready.iter().filter(|p| p.created_by.is_some()) {
            sheets |= 1 << piece.id.sheet_index;
        }
        (sheets.count_ones() as usize) < self.open_sheets
    }

    fn can_split(self, state: &State, piece: &Piece, split: &Split, job: &SawJob2D) -> bool {
        let waiting = state.staged - usize::from(piece.created_by.is_some());
        waiting + split.children.len() <= self.staged_pieces
            || waiting + split.children.iter().filter(|p| !p.terminal(job)).count()
                <= self.staged_pieces
    }
}

// Ancestry operation IDs are trace-local. They do not change any future move;
// the retained representative supplies its own valid creating-cut dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReadyKey {
    id: WorkpieceId2D,
    stock_index: usize,
    parts: Rc<[usize]>,
    orientation: u8,
}

// Sequential search never touches a later sheet before finishing this one, so
// the pieces of the next sheet to cut determine every other ready workpiece.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FutureKey {
    ready: Vec<ReadyKey>,
    next_sheet: Option<usize>,
    active_setup: Option<(SawSetupKind2D, u32)>,
    used_accessories: u8,
}

// Fold the fields that usually differ into one word. Equality still compares
// every field, so a collision costs time and never merges two futures.
impl std::hash::Hash for FutureKey {
    fn hash<H: std::hash::Hasher>(&self, hasher: &mut H) {
        let mix = |hash: u64, [a, b]: [u32; 2]| {
            (hash.rotate_left(5) ^ (u64::from(a) << 32 | u64::from(b)))
                .wrapping_mul(0x517c_c1b7_2722_0a95)
        };
        let setup = self.active_setup.map_or([0, 0], |(kind, distance)| [kind as u32, distance]);
        hasher.write_u64(self.ready.iter().fold(mix(0, setup), |hash, piece| {
            let b = piece.id.bounds;
            mix(mix(mix(hash, [b.x, b.y]), [b.width, b.height]), [piece.orientation.into(), 0])
        }));
    }
}

fn future_key(
    state: &State,
    index: usize,
    split: &Split,
    edge: ReferenceEdge2D,
    job: &SawJob2D,
    options: &SawPlanOptions2D,
) -> FutureKey {
    debug_assert!(!options.batch_across_sheets);
    let change = transition(state, index, split.cut, edge, options);
    let key = |p: &Piece, orientation| ReadyKey {
        id: p.id,
        stock_index: job.stock_indices[p.id.sheet_index],
        parts: Rc::clone(&p.parts),
        orientation,
    };
    let rest = || state.ready.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, p)| p);
    let children = || split.children.iter().filter(|p| !p.terminal(job));
    // Ready pieces are sorted by sheet, but the last cut on a sheet moves on.
    let sheet = children().map(|p| p.id.sheet_index).chain(rest().map(|p| p.id.sheet_index)).min();
    let mut ready: Vec<_> = rest()
        .take_while(|p| Some(p.id.sheet_index) == sheet)
        .map(|p| key(p, p.orientation))
        .collect();
    ready.extend(
        children().filter(|p| Some(p.id.sheet_index) == sheet).map(|p| key(p, change.orientation)),
    );
    // Workpieces are disjoint, so their identities are a total order.
    ready.sort_unstable_by_key(|p| p.id);
    FutureKey {
        next_sheet: sheet,
        ready,
        active_setup: Some((change.setup.kind, change.setup.distance)),
        used_accessories: change.used_accessories,
    }
}

fn dominates(a: SawCounts2D, b: SawCounts2D) -> bool {
    a.cuts <= b.cuts
        && a.initial_setups <= b.initial_setups
        && a.setup_changes <= b.setup_changes
        && a.rotations <= b.rotations
        && a.handling <= b.handling
}

#[derive(Default)]
struct DominanceTable {
    entries: HashMap<Rc<FutureKey>, Vec<SawCounts2D>>,
    units: usize,
    peak_units: usize,
    saturated: bool,
    // The last admitted move beat a recorded one with the same future.
    displaced: bool,
}

impl DominanceTable {
    // For R ready pieces on the current sheet, key construction, hashing and
    // lookup cost O(R log R). Part lists are shared, so a match compares them by
    // pointer. The caller only filters its S retained successors after a move
    // displaced an entry, or once the table can no longer record every key.
    // Keys and Pareto fronts consume at most 65,536 scalar storage units, excluding
    // allocator overhead, traces, beam storage and the separate geometry cache.
    // Once full, uncached moves remain eligible: memory pressure never discards a state.
    fn admit(&mut self, key: &Rc<FutureKey>, counts: SawCounts2D) -> bool {
        self.displaced = false;
        if let Some(front) = self.entries.get_mut(key) {
            if front.iter().any(|&old| dominates(old, counts)) {
                return false;
            }
            let removed = front.iter().filter(|&&old| dominates(counts, old)).count();
            let new_units = self.units.saturating_sub(5 * removed).saturating_add(5);
            if new_units > 65536 {
                self.saturated = true;
                return true;
            }
            front.retain(|&old| !dominates(counts, old));
            front.push(counts);
            self.units = new_units;
            self.displaced = removed > 0;
        } else {
            let units = 16 + key.ready.iter().map(|p| 8 + p.parts.len()).sum::<usize>() + 5;
            // Each key costs at least 21 units, so the unit cap also bounds key count.
            if units > 65536usize.saturating_sub(self.units) {
                self.saturated = true;
                return true;
            }
            self.entries.insert(Rc::clone(key), vec![counts]);
            self.units += units;
        }
        self.peak_units = self.peak_units.max(self.units);
        true
    }
}

struct Trace {
    previous: Option<Rc<Trace>>,
    operations: Vec<SawOperation2D>,
    pieces: Vec<SawWorkpiece2D>,
}

fn score(c: SawCounts2D, w: SawWeights2D) -> f64 {
    c.cuts as f64 * w.cut
        + c.initial_setups as f64 * w.initial_setup
        + c.setup_changes as f64 * w.setup_change
        + c.rotations as f64 * w.rotation
        + c.handling as f64 * w.handling
}

fn compare(a: &State, b: &State, o: &SawPlanOptions2D) -> Ordering {
    compare_counts(a.counts, b.counts, o)
}

pub(super) fn compare_counts(a: SawCounts2D, b: SawCounts2D, o: &SawPlanOptions2D) -> Ordering {
    let primary = match o.objective {
        SawObjective2D::FewestSetupChanges => {
            (a.initial_setups + a.setup_changes).cmp(&(b.initial_setups + b.setup_changes))
        }
        SawObjective2D::FewestCuts => a.cuts.cmp(&b.cuts),
        SawObjective2D::WeightedEffort => Ordering::Equal,
    };
    primary
        .then_with(|| score(a, o.weights).total_cmp(&score(b, o.weights)))
        .then_with(|| a.cuts.cmp(&b.cuts))
        .then_with(|| {
            (a.initial_setups + a.setup_changes).cmp(&(b.initial_setups + b.setup_changes))
        })
        .then_with(|| a.rotations.cmp(&b.rotations))
        .then_with(|| a.handling.cmp(&b.handling))
}

fn setting_distance(piece: &Piece, cut: Cut, edge: ReferenceEdge2D) -> u32 {
    let b = piece.id.bounds;
    let band = cut.band;
    match edge {
        ReferenceEdge2D::Left => band.x - b.x,
        ReferenceEdge2D::Right => b.x.saturating_add(b.width) - band.x.saturating_add(band.width),
        ReferenceEdge2D::Top => band.y - b.y,
        ReferenceEdge2D::Bottom => {
            b.y.saturating_add(b.height) - band.y.saturating_add(band.height)
        }
    }
}

fn edges(
    piece: &Piece,
    cut: Cut,
    machine: SawMachine2D,
    stops: StopLimits,
) -> impl Iterator<Item = ReferenceEdge2D> {
    let (candidates, limit) = match cut.axis {
        SawAxis2D::Vertical => ([ReferenceEdge2D::Left, ReferenceEdge2D::Right], stops.rip_fence),
        SawAxis2D::Horizontal => {
            ([ReferenceEdge2D::Top, ReferenceEdge2D::Bottom], stops.crosscut_stop)
        }
    };
    let limit = if machine == SawMachine2D::PanelSaw { stops.panel_stop } else { limit }
        .unwrap_or(u32::MAX);
    candidates
        .into_iter()
        .filter(move |&edge| (1..=limit).contains(&setting_distance(piece, cut, edge)))
}

#[derive(Default)]
struct SplitCache {
    entries: BTreeMap<WorkpieceId2D, Rc<Vec<Rc<Split>>>>,
    units: usize,
}

// Shared geometry is independent of machine state. Capping the cache at 4096
// workpieces and 65,536 storage units bounds memory; larger misses are not cached.
fn cached_splits(job: &SawJob2D, piece: &Piece, cache: &mut SplitCache) -> Rc<Vec<Rc<Split>>> {
    if let Some(found) = cache.entries.get(&piece.id) {
        return Rc::clone(found);
    }
    let result = Rc::new(splits(job, piece).into_iter().map(Rc::new).collect::<Vec<_>>());
    let units = result
        .iter()
        .map(|s| 16 + s.children.iter().map(|p| 8 + p.parts.len()).sum::<usize>())
        .sum::<usize>();
    if cache.entries.len() < 4096 && units <= 65536usize.saturating_sub(cache.units) {
        cache.units += units;
        cache.entries.insert(piece.id, Rc::clone(&result));
    }
    result
}

struct BaselineFrame {
    piece_id: WorkpieceId2D,
    base_state: State,
    choices: Vec<(Cut, ReferenceEdge2D, SawCounts2D)>,
    next: usize,
    pending: Vec<WorkpieceId2D>,
    active_choice: bool,
}

fn baseline_frame(
    state: &State,
    piece_id: WorkpieceId2D,
    job: &SawJob2D,
    o: &SawPlanOptions2D,
    common_trim: bool,
    stops: StopLimits,
    stop_blocked: &mut bool,
) -> BaselineFrame {
    let piece_index = state.ready.binary_search_by_key(&piece_id, |p| p.id).unwrap_or(0);
    let piece = &state.ready[piece_index];
    let mut choices = Vec::new();
    for cut in cut_candidates(job, piece) {
        if let Some(best) = edges(piece, cut, o.machine, stops)
            .map(|edge| (cut, edge, transition(state, piece_index, cut, edge, o).counts))
            .min_by(|a, b| compare_counts(a.2, b.2, o))
        {
            choices.push(best);
        } else if !*stop_blocked && split_at(job, piece, cut).is_some() {
            *stop_blocked = true;
        }
    }
    choices.sort_by(|a, b| compare_counts(a.2, b.2, o));
    // An outer trim shared by every descendant costs one pass here. If we
    // separate the strips first, every strip can need the same trim again.
    // Reuse the ordinary partitioner and backtracking for narrow margins.
    if common_trim && piece.parts.len() > 1 {
        let bounds = occupied(job, piece);
        choices.sort_by_key(|(cut, _, _)| !outer_trim(*cut, bounds));
    }
    BaselineFrame {
        piece_id,
        base_state: state.clone(),
        choices,
        next: 0,
        pending: Vec::new(),
        active_choice: false,
    }
}

fn occupied(job: &SawJob2D, piece: &Piece) -> [u32; 4] {
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for &i in piece.parts.iter() {
        let part = &job.layouts[piece.id.sheet_index].placements[i];
        bounds[0] = bounds[0].min(part.x);
        bounds[1] = bounds[1].min(part.y);
        bounds[2] = bounds[2].max(part.x.saturating_add(part.width));
        bounds[3] = bounds[3].max(part.y.saturating_add(part.height));
    }
    bounds
}

fn outer_trim(cut: Cut, [left, top, right, bottom]: [u32; 4]) -> bool {
    let b = cut.band;
    match cut.axis {
        SawAxis2D::Vertical => b.x == right || b.x.saturating_add(b.width) == left,
        SawAxis2D::Horizontal => b.y == bottom || b.y.saturating_add(b.height) == top,
    }
}

// Piece-wise iterative DFS decomposes each workpiece independently and memoizes
// infeasible rectangles per sheet so failure in one sibling never re-explores
// alternative trees for a completed sibling.
fn construct(
    start: &State,
    job: &SawJob2D,
    o: &SawPlanOptions2D,
    common_trim: bool,
    stops: StopLimits,
    evaluated: &mut usize,
) -> Result<State, SawPlanError2D> {
    let mut state = start.clone();
    let roots: Vec<WorkpieceId2D> = start.ready.iter().map(|p| p.id).collect();
    for root_id in roots {
        let sheet_index = root_id.sheet_index;
        let mut dead: BTreeSet<SawRect2D> = BTreeSet::new();
        let mut stop_blocked = false;
        let mut stack =
            vec![baseline_frame(&state, root_id, job, o, common_trim, stops, &mut stop_blocked)];
        while let Some(frame) = stack.last_mut() {
            if frame.active_choice {
                if let Some(child_id) = frame.pending.pop() {
                    let next_frame = baseline_frame(
                        &state,
                        child_id,
                        job,
                        o,
                        common_trim,
                        stops,
                        &mut stop_blocked,
                    );
                    stack.push(next_frame);
                } else {
                    stack.pop();
                }
                continue;
            }
            if let Some(&(cut, edge, _)) = frame.choices.get(frame.next) {
                if *evaluated == o.search.baseline_max_states {
                    return Err(SawPlanError2D::BaselineLimit {
                        limit: o.search.baseline_max_states,
                    });
                }
                *evaluated += 1;
                frame.next += 1;
                let piece_index = frame
                    .base_state
                    .ready
                    .binary_search_by_key(&frame.piece_id, |p| p.id)
                    .unwrap_or(0);
                if let Some(split) = split_at(job, &frame.base_state.ready[piece_index], cut) {
                    let mut kids: Vec<(usize, WorkpieceId2D)> = split
                        .children
                        .iter()
                        .filter(|c| !c.parts.is_empty() && c.finished(job).is_none())
                        .map(|c| (c.parts.len(), c.id))
                        .collect();
                    if kids.iter().any(|(_, id)| dead.contains(&id.bounds)) {
                        continue;
                    }
                    state = apply(&frame.base_state, piece_index, &split, edge, job, o);
                    // Solve the larger remaining piece first so repeated rips keep the active setup.
                    kids.sort_by_key(|&(parts, id)| (parts, id));
                    frame.pending = kids.into_iter().map(|(_, id)| id).collect();
                    frame.active_choice = true;
                }
            } else {
                dead.insert(frame.piece_id.bounds);
                stack.pop();
                if let Some(parent) = stack.last_mut() {
                    parent.active_choice = false;
                    parent.pending.clear();
                } else {
                    return Err(if stop_blocked {
                        SawPlanError2D::NoLayout
                    } else {
                        SawPlanError2D::NonGuillotine { sheet_index }
                    });
                }
            }
        }
    }
    Ok(state)
}

fn record(
    piece: &Piece,
    parent: Option<WorkpieceId2D>,
    job: &SawJob2D,
    min: u32,
) -> SawWorkpiece2D {
    SawWorkpiece2D {
        id: piece.id,
        parent,
        created_by: piece.created_by,
        finished_part: piece.finished(job),
        usable_offcut: piece.parts.is_empty()
            && piece.id.bounds.width >= min
            && piece.id.bounds.height >= min,
    }
}

fn initial(job: &SawJob2D, o: &SawPlanOptions2D) -> (State, Vec<SawWorkpiece2D>) {
    let mut ready = Vec::new();
    let mut roots = Vec::new();
    for (sheet_index, layout) in job.layouts.iter().enumerate() {
        let piece = Piece {
            id: WorkpieceId2D {
                sheet_index,
                bounds: SawRect2D { x: 0, y: 0, width: layout.width, height: layout.height },
            },
            parts: (0..layout.placements.len()).collect(),
            orientation: 0,
            created_by: None,
        };
        roots.push(record(&piece, None, job, o.min_usable_side));
        if !piece.terminal(job) {
            ready.push(Rc::new(piece));
        }
    }
    (
        State {
            ready,
            staged: 0,
            peak_staged: 0,
            active_setup: None,
            used_accessories: 0,
            counts: SawCounts2D::default(),
            trace: None,
        },
        roots,
    )
}

struct Transition {
    orientation: u8,
    setup: SawSetup2D,
    setup_change: Option<bool>,
    used_accessories: u8,
    counts: SawCounts2D,
}

// Score a move without cloning ready workpieces, geometry, ancestry or traces.
fn transition(
    state: &State,
    index: usize,
    cut: Cut,
    edge: ReferenceEdge2D,
    o: &SawPlanOptions2D,
) -> Transition {
    let piece = &state.ready[index];
    let distance = setting_distance(piece, cut, edge);
    let orientation = match edge {
        ReferenceEdge2D::Left => 0,
        ReferenceEdge2D::Top => 3,
        ReferenceEdge2D::Right => 2,
        ReferenceEdge2D::Bottom => 1,
    };
    let kind = match (o.machine, cut.axis) {
        (SawMachine2D::PanelSaw, _) => SawSetupKind2D::PanelStop,
        (_, SawAxis2D::Vertical) => SawSetupKind2D::RipFence,
        (_, SawAxis2D::Horizontal) => SawSetupKind2D::CrosscutStop,
    };
    let setup = SawSetup2D { kind, distance };
    let mut counts = state.counts;
    counts.cuts += 1;
    counts.handling += 1;
    if orientation != piece.orientation {
        counts.rotations += 1;
    }
    let bit = match kind {
        SawSetupKind2D::RipFence => 1,
        SawSetupKind2D::CrosscutStop => 2,
        SawSetupKind2D::PanelStop => 4,
    };
    let setup_change =
        (state.active_setup != Some(setup)).then_some(state.used_accessories & bit == 0);
    match setup_change {
        Some(true) => counts.initial_setups += 1,
        Some(false) => counts.setup_changes += 1,
        None => {}
    }
    Transition {
        orientation,
        setup,
        setup_change,
        used_accessories: state.used_accessories | bit,
        counts,
    }
}

fn apply(
    state: &State,
    index: usize,
    split: &Split,
    edge: ReferenceEdge2D,
    job: &SawJob2D,
    o: &SawPlanOptions2D,
) -> State {
    let piece = &state.ready[index];
    let b = piece.id.bounds;
    let band = split.cut.band;
    let change = transition(state, index, split.cut, edge, o);
    let orientation = change.orientation;
    let distance = change.setup.distance;
    let mut next = State {
        ready: Vec::new(),
        staged: state.staged - usize::from(piece.created_by.is_some()),
        peak_staged: state.peak_staged,
        active_setup: Some(change.setup),
        used_accessories: change.used_accessories,
        counts: change.counts,
        trace: None,
    };
    let c = state.counts;
    let offset = c.cuts + c.initial_setups + c.setup_changes + c.rotations + c.handling;
    let mut operations = Vec::with_capacity(4);
    let mut emit = |action| {
        operations.push(SawOperation2D {
            id: offset + operations.len(),
            workpiece: piece.id,
            depends_on: piece.created_by,
            action,
        })
    };
    emit(SawAction2D::Handle);
    if orientation != piece.orientation {
        emit(SawAction2D::Rotate { quarter_turns: orientation });
    }
    if let Some(initial) = change.setup_change {
        emit(SawAction2D::Setup { setup: change.setup, initial });
    }
    let cut_id = offset + operations.len();
    let mut records = Vec::with_capacity(2);
    next.ready = state
        .ready
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(_, p)| Rc::clone(p))
        .collect();
    for child in &split.children {
        let mut child = child.clone();
        child.orientation = orientation;
        child.created_by = Some(cut_id);
        records.push(record(&child, Some(piece.id), job, o.min_usable_side));
        if !child.terminal(job) {
            next.staged += 1;
            next.ready.push(Rc::new(child));
        }
    }
    next.peak_staged = next.peak_staged.max(next.staged);
    // Sorting references is cheap and makes enumeration independent of insertion order.
    next.ready.sort_by_key(|p| p.id);
    let segment = match split.cut.axis {
        SawAxis2D::Vertical => SawSegment2D {
            from_x: band.x,
            from_y: b.y,
            to_x: band.x,
            to_y: b.y.saturating_add(b.height),
        },
        SawAxis2D::Horizontal => SawSegment2D {
            from_x: b.x,
            from_y: band.y,
            to_x: b.x.saturating_add(b.width),
            to_y: band.y,
        },
    };
    operations.push(SawOperation2D {
        id: cut_id,
        workpiece: piece.id,
        depends_on: piece.created_by,
        action: SawAction2D::Cut {
            axis: split.cut.axis,
            reference_edge: edge,
            setting: distance,
            kerf: job.problem.sheets[job.stock_indices[piece.id.sheet_index]].kerf,
            kerf_region: band,
            segment,
            children: split.children.iter().map(|p| p.id).collect(),
        },
    });
    next.trace =
        Some(Rc::new(Trace { previous: state.trace.clone(), operations, pieces: records }));
    next
}

struct ScheduledMove {
    index: usize,
    split: Rc<Split>,
    edge: ReferenceEdge2D,
    counts: SawCounts2D,
}

fn cut_tree(schedule: &State) -> BTreeMap<WorkpieceId2D, Cut> {
    let mut tree = BTreeMap::new();
    let mut cursor = schedule.trace.as_deref();
    while let Some(trace) = cursor {
        for op in &trace.operations {
            if let SawAction2D::Cut { axis, kerf_region, .. } = op.action {
                tree.insert(op.workpiece, Cut { axis, band: kerf_region });
            }
        }
        cursor = trace.previous.as_deref();
    }
    tree
}

// Replay a validated tree in the order that needs the fewest rack slots. The
// waiting sibling holds one slot, so finish the child with the smaller
// requirement first. This is optimal for a fixed tree, one sheet at a time. It
// is a fallback for small racks and costs one move per cut, outside the budget.
fn schedule_for_rack(
    start: &State,
    schedule: &State,
    job: &SawJob2D,
    o: &SawPlanOptions2D,
    stops: StopLimits,
    space: Workspace,
) -> Option<State> {
    let tree = cut_tree(schedule);
    // Parents precede children, so a reverse scan resolves every requirement.
    let mut order: Vec<Rc<Piece>> = start.ready.clone();
    let mut splits = BTreeMap::new();
    let mut next = 0;
    while let Some(piece) = order.get(next).cloned() {
        let split = split_at(job, &piece, *tree.get(&piece.id)?)?;
        order.extend(split.children.iter().filter(|p| !p.terminal(job)).cloned().map(Rc::new));
        splits.insert(piece.id, split);
        next += 1;
    }
    let mut slots = BTreeMap::<WorkpieceId2D, usize>::new();
    for piece in order.iter().rev() {
        let mut needs: Vec<_> =
            splits[&piece.id].children.iter().filter_map(|p| slots.get(&p.id).copied()).collect();
        needs.sort_unstable();
        let need = match needs[..] {
            [low, high] => high.max(low + 1),
            [only] => only,
            _ => 1,
        };
        slots.insert(piece.id, need);
    }
    let mut state = start.clone();
    let mut stack: Vec<_> = start.ready.iter().rev().map(|p| p.id).collect();
    while let Some(id) = stack.pop() {
        let index = state.ready.binary_search_by_key(&id, |p| p.id).ok()?;
        let split = &splits[&id];
        let edge = edges(&state.ready[index], split.cut, o.machine, stops)
            .map(|edge| (edge, transition(&state, index, split.cut, edge, o).counts))
            .min_by(|a, b| compare_counts(a.1, b.1, o))?
            .0;
        state = apply(&state, index, split, edge, job, o);
        if state.staged > space.staged_pieces {
            return None;
        }
        let mut children: Vec<_> =
            split.children.iter().filter(|p| slots.contains_key(&p.id)).map(|p| p.id).collect();
        children.sort_by_key(|id| std::cmp::Reverse(slots[id]));
        stack.extend(children);
    }
    Some(state)
}

// Schedule the validated baseline tree without enumerating alternate decompositions.
// Candidate scoring shares the optimization budget; only selected states allocate traces.
fn schedule_baseline_tree(
    start: &State,
    baseline: &State,
    job: &SawJob2D,
    o: &SawPlanOptions2D,
    explored: &mut usize,
    stops: StopLimits,
    space: Workspace,
) -> Option<State> {
    if *explored == o.search.max_states {
        return None;
    }
    let tree = cut_tree(baseline);
    let mut tree_splits: BTreeMap<WorkpieceId2D, Rc<Split>> = BTreeMap::new();
    let mut state = start.clone();
    while !state.ready.is_empty() {
        let mut best: Option<ScheduledMove> = None;
        let can_open = space.can_open(&state);
        for (index, piece) in state.ready.iter().enumerate() {
            if !o.batch_across_sheets && piece.id.sheet_index != state.ready[0].id.sheet_index {
                break;
            }
            if !can_open && piece.created_by.is_none() {
                continue;
            }
            if *explored == o.search.max_states {
                return None;
            }
            let split = if let Some(split) = tree_splits.get(&piece.id) {
                Rc::clone(split)
            } else {
                let split = Rc::new(split_at(job, piece, *tree.get(&piece.id)?)?);
                tree_splits.insert(piece.id, Rc::clone(&split));
                split
            };
            if !space.can_split(&state, piece, &split, job) {
                continue;
            }
            for edge in edges(piece, split.cut, o.machine, stops) {
                if *explored == o.search.max_states {
                    return None;
                }
                *explored += 1;
                let counts = transition(&state, index, split.cut, edge, o).counts;
                if best.as_ref().is_none_or(|b| compare_counts(counts, b.counts, o).is_lt()) {
                    best = Some(ScheduledMove { index, split: Rc::clone(&split), edge, counts });
                }
            }
        }
        let best = best?;
        state = apply(&state, best.index, &best.split, best.edge, job, o);
    }
    Some(state)
}

// Partial states are worthless once the budget runs out. Narrow the beam when
// repeating the cost of this level for every remaining cut would exhaust it.
fn affordable_width(beam: &[State], spent: usize, left: usize, limit: usize) -> usize {
    // A cut splits one workpiece, so a group of p parts needs at least p - 1.
    let cuts = |s: &State| s.ready.iter().map(|p| p.parts.len().max(2) - 1).sum::<usize>();
    let levels = beam.iter().map(cuts).max().unwrap_or(0).saturating_sub(1);
    let affordable = left.saturating_mul(beam.len()) / levels.saturating_mul(spent).max(1);
    affordable.clamp(1, limit)
}

// A ranked move borrows its parent and shares cached geometry. Only retained
// moves allocate operation traces and ready-workpiece vectors.
struct BeamMove<'a> {
    key: Option<Rc<FutureKey>>,
    state: &'a State,
    index: usize,
    split: Rc<Split>,
    edge: ReferenceEdge2D,
    counts: SawCounts2D,
}

pub(super) fn plan(job: &SawJob2D, o: &SawPlanOptions2D) -> Result<SawPlan2D, SawPlanError2D> {
    plan_with_stops(
        job,
        o,
        StopLimits::default(),
        Workspace { open_sheets: usize::MAX, staged_pieces: usize::MAX },
    )
}

pub(super) fn plan_with_stops(
    job: &SawJob2D,
    o: &SawPlanOptions2D,
    stops: StopLimits,
    space: Workspace,
) -> Result<SawPlan2D, SawPlanError2D> {
    let (start, roots) = initial(job, o);
    let mut cache = SplitCache::default();
    let mut baseline_states = 0;
    let baseline = construct(&start, job, o, false, stops, &mut baseline_states)?;
    let baseline_counts = baseline.counts;
    let baseline_effort_score = score(baseline_counts, o.weights);
    let mut explored_states = 0;
    let scheduled =
        schedule_baseline_tree(&start, &baseline, job, o, &mut explored_states, stops, space);
    // The depth-first baseline still supplies a tree even when its original
    // order exceeds rack capacity. Only feasible schedules may win.
    let mut incumbent = if baseline.peak_staged <= space.staged_pieces {
        Some(baseline)
    } else if scheduled.is_none() {
        schedule_for_rack(&start, &baseline, job, o, stops, space)
    } else {
        None
    };
    if let Some(scheduled) = scheduled
        && incumbent.as_ref().is_none_or(|old| compare(&scheduled, old, o).is_lt())
    {
        incumbent = Some(scheduled);
    }
    let trim_budget = (o.search.max_states - explored_states) / 3;
    if trim_budget > 0
        && start.ready.iter().any(|piece| {
            let b = piece.id.bounds;
            piece.parts.len() > 1 && occupied(job, piece) != [0, 0, b.width, b.height]
        })
    {
        let mut options = *o;
        options.search.baseline_max_states = trim_budget.min(o.search.baseline_max_states);
        let mut used = 0;
        let trimmed = construct(&start, job, &options, true, stops, &mut used);
        explored_states += used;
        if let Ok(trimmed) = trimmed {
            if let Some(grouped) =
                schedule_baseline_tree(&start, &trimmed, job, o, &mut explored_states, stops, space)
                && incumbent.as_ref().is_none_or(|old| compare(&grouped, old, o).is_lt())
            {
                incumbent = Some(grouped);
            }
            if trimmed.peak_staged <= space.staged_pieces
                && incumbent.as_ref().is_none_or(|old| compare(&trimmed, old, o).is_lt())
            {
                incumbent = Some(trimmed);
            } else if incumbent.is_none() {
                incumbent = schedule_for_rack(&start, &trimmed, job, o, stops, space);
            }
        }
    }
    let mut beam = if start.ready.is_empty() { Vec::new() } else { vec![start] };
    let mut budget_exhausted = false;
    let mut beam_pruned = false;
    let mut dominated_states = 0;
    let mut peak_dominance_units = 0;
    let mut dominance_table_saturated = false;
    // Search memory is bounded by beam_width, plus at most one successor batch.
    // Trace prefixes are shared through Rc; layouts and labels are never cloned per state.
    'search: while !beam.is_empty() {
        // A repeated-sheet release fixture was about 8x slower with batched
        // canonical pruning, with no effort improvement. Sequential search
        // benefited, so batched beams bypass key construction and table work.
        let mut dominance = (!o.batch_across_sheets).then(DominanceTable::default);
        let mut successors: Vec<BeamMove<'_>> = Vec::new();
        let before = explored_states;
        for state in &beam {
            let can_open = space.can_open(state);
            for (index, piece) in state.ready.iter().enumerate() {
                if !o.batch_across_sheets && piece.id.sheet_index != state.ready[0].id.sheet_index {
                    break;
                }
                if !can_open && piece.created_by.is_none() {
                    continue;
                }
                if explored_states == o.search.max_states {
                    budget_exhausted = true;
                    break 'search;
                }
                let splits = cached_splits(job, piece, &mut cache);
                for split in splits.iter() {
                    if !space.can_split(state, piece, split, job) {
                        continue;
                    }
                    for edge in edges(piece, split.cut, o.machine, stops) {
                        if explored_states == o.search.max_states {
                            budget_exhausted = true;
                            break 'search;
                        }
                        explored_states += 1;
                        let counts = transition(state, index, split.cut, edge, o).counts;
                        if state.ready.len() == 1 && split.children.iter().all(|p| p.terminal(job))
                        {
                            if incumbent
                                .as_ref()
                                .is_none_or(|old| compare_counts(counts, old.counts, o).is_lt())
                            {
                                incumbent = Some(apply(state, index, split, edge, job, o));
                            }
                        } else {
                            let key = if let Some(dominance) = dominance.as_mut() {
                                let key = Rc::new(future_key(state, index, split, edge, job, o));
                                let admitted = dominance.admit(&key, counts);
                                dominated_states += usize::from(!admitted);
                                peak_dominance_units =
                                    peak_dominance_units.max(dominance.peak_units);
                                dominance_table_saturated |= dominance.saturated;
                                if !admitted {
                                    continue;
                                }
                                if dominance.displaced || dominance.saturated {
                                    successors.retain(|m| {
                                        !dominates(counts, m.counts) || m.key.as_ref() != Some(&key)
                                    });
                                }
                                Some(key)
                            } else {
                                None
                            };
                            successors.push(BeamMove {
                                key,
                                state,
                                index,
                                split: Rc::clone(split),
                                edge,
                                counts,
                            });
                        }
                        // Bound retained memory even when one workpiece has many splits.
                        if successors.len() >= o.search.beam_width.saturating_mul(2) {
                            successors.sort_by(|a, b| compare_counts(a.counts, b.counts, o));
                            successors.truncate(o.search.beam_width);
                            beam_pruned = true;
                        }
                    }
                }
            }
        }
        successors.sort_by(|a, b| compare_counts(a.counts, b.counts, o));
        let width = affordable_width(
            &beam,
            explored_states - before,
            o.search.max_states - explored_states,
            o.search.beam_width,
        );
        if successors.len() > width {
            beam_pruned = true;
            successors.truncate(width);
        }
        beam = successors
            .into_iter()
            .map(|m| apply(m.state, m.index, &m.split, m.edge, job, o))
            .collect();
    }
    let incumbent = incumbent.ok_or(SawPlanError2D::NoLayout)?;
    let mut traces = Vec::new();
    let mut cursor = incumbent.trace.as_deref();
    while let Some(trace) = cursor {
        traces.push(trace);
        cursor = trace.previous.as_deref();
    }
    let mut operations = Vec::new();
    let mut workpieces = roots;
    for trace in traces.into_iter().rev() {
        operations.extend_from_slice(&trace.operations);
        workpieces.extend_from_slice(&trace.pieces);
    }
    let sheet_views = job
        .stock_indices
        .iter()
        .enumerate()
        .map(|(sheet_index, &stock_index)| SawSheetView2D {
            sheet_index_in_solution: sheet_index,
            stock_index,
            operation_ids: operations
                .iter()
                .filter(|op| op.workpiece.sheet_index == sheet_index)
                .map(|op| op.id)
                .collect(),
        })
        .collect();
    Ok(SawPlan2D {
        schema_version: 1,
        machine: o.machine,
        objective: o.objective,
        batch_across_sheets: o.batch_across_sheets,
        operations,
        workpieces,
        sheet_views,
        counts: incumbent.counts,
        effective_weights: o.weights,
        effort_score: score(incumbent.counts, o.weights),
        search: SawSearchReport2D {
            limits: o.search,
            baseline_states,
            explored_states,
            budget_exhausted,
            beam_pruned,
            dominated_states,
            peak_dominance_units,
            dominance_table_saturated,
            optimality: if budget_exhausted || beam_pruned {
                SawOptimality2D::Heuristic
            } else {
                SawOptimality2D::OptimalWithinCandidateModel
            },
            baseline_effort_score,
            baseline_counts,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> FutureKey {
        FutureKey {
            ready: vec![ReadyKey {
                id: WorkpieceId2D {
                    sheet_index: 0,
                    bounds: SawRect2D { x: 0, y: 0, width: 20, height: 20 },
                },
                stock_index: 0,
                parts: [0, 1].into(),
                orientation: 0,
            }],
            next_sheet: Some(0),
            active_setup: Some((SawSetupKind2D::RipFence, 10)),
            used_accessories: 1,
        }
    }

    #[test]
    fn split_cache_capacity_only_affects_reuse() {
        use crate::two_d::{RectDemand2D, Sheet2D, TwoDProblem, solve_2d_indexed};
        let problem = TwoDProblem {
            sheets: vec![Sheet2D {
                name: "stock".into(),
                width: 20,
                height: 20,
                kerf: 0,
                cost: 1.,
                quantity: Some(1),
                edge_kerf_relief: false,
            }],
            demands: vec![RectDemand2D {
                name: "half".into(),
                width: 10,
                height: 20,
                quantity: 2,
                can_rotate: false,
            }],
        };
        let packed = solve_2d_indexed(&problem, Default::default()).expect("two halves");
        let job = SawJob2D::from_indexed(&problem, &packed);
        let root = &initial(&job, &Default::default()).0.ready[0];
        let mut cache = SplitCache::default();
        let expected = cached_splits(&job, root, &mut cache);
        assert_eq!(expected.len(), 1);
        assert!(Rc::ptr_eq(&expected, &cached_splits(&job, root, &mut cache)));
        let size = cache.units;
        cache.entries.clear();
        cache.units = 65536 - size + 1;
        assert_eq!(cached_splits(&job, root, &mut cache)[0].cut.band, expected[0].cut.band);
        assert!(cache.entries.is_empty());
        cache.units = 0;
        for x in 1..=4096 {
            let mut id = root.id;
            id.bounds.x = x;
            cache.entries.insert(id, Rc::default());
        }
        assert_eq!(cached_splits(&job, root, &mut cache)[0].cut.band, expected[0].cut.band);
        assert!(!cache.entries.contains_key(&root.id));
    }

    #[test]
    fn key_distinguishes_every_future_constraint_even_for_equal_dimensions() {
        let original = key();
        for mutation in 0..8 {
            let mut changed = original.clone();
            match mutation {
                0 => changed.ready[0].id.sheet_index = 1,
                1 => changed.ready[0].stock_index = 1,
                2 => changed.ready[0].parts = [2, 3].into(),
                3 => changed.ready[0].orientation = 2,
                4 => changed.next_sheet = None,
                5 => changed.active_setup = Some((SawSetupKind2D::CrosscutStop, 10)),
                6 => changed.active_setup = Some((SawSetupKind2D::RipFence, 11)),
                _ => changed.used_accessories = 3,
            }
            assert_ne!(original, changed);
        }
    }

    #[test]
    fn dominance_keeps_tradeoffs_and_bypasses_full_tables() {
        let key = Rc::new(key());
        let mut table = DominanceTable::default();
        let cuts = SawCounts2D { cuts: 2, rotations: 0, ..Default::default() };
        let turns = SawCounts2D { cuts: 1, rotations: 1, ..Default::default() };
        assert!(table.admit(&key, cuts));
        assert!(table.admit(&key, turns));
        assert!(!table.admit(&key, cuts));
        assert_eq!(table.entries[&key].len(), 2);
        // Fill the remaining space. An incomparable state must still be explored,
        // without evicting or recording a partial frontier.
        let mut filling = FutureKey::clone(&key);
        filling.ready[0].parts = vec![0; 65536 - table.units - 29].into();
        assert!(table.admit(&Rc::new(filling), cuts));
        assert_eq!(table.units, 65536);
        let setup = SawCounts2D { initial_setups: 1, ..Default::default() };
        assert!(table.admit(&key, setup));
        assert_eq!(table.entries[&key], [cuts, turns]);
        assert!(table.saturated);
        let mut oversized = FutureKey::clone(&key);
        oversized.ready[0].parts = vec![0; 65536].into();
        let oversized = Rc::new(oversized);
        assert!(table.admit(&oversized, cuts));
        assert!(table.saturated);
        assert!(table.peak_units <= 65536);
        assert!(!table.entries.contains_key(&oversized));
    }
}
