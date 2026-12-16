use super::{CncError, Operation, Route, Timing};

pub(super) fn transition(machine: &Timing, prev: Option<&Operation>, next: &Operation) -> f64 {
    let change = machine.changed(prev, next);
    machine.rapid(machine.travel(prev, next))
        + if change { machine.machine.change_seconds } else { 0. }
}

// Generate only prerequisite-closed subsets. Extending in topological order
// emits every feasible set once, always after all of its proper subsets.
// Keep the cost table within the old 14-operation Held-Karp budget.
fn subsets(required: &[usize]) -> Result<Option<Vec<usize>>, CncError> {
    const MAX_CELLS: usize = 14 * (1 << 14);
    let n = required.len();
    let limit = MAX_CELLS / n;
    if (1usize << required.iter().filter(|&&bits| bits == 0).count()) > limit {
        return Ok(None);
    }
    let mut masks = vec![0_usize];
    let mut done = 0;
    for _ in 0..n {
        let Some((i, &parents)) = required
            .iter()
            .enumerate()
            .find(|&(i, &parents)| done & (1 << i) == 0 && parents & !done == 0)
        else {
            return Err(CncError::Cycle);
        };
        done |= 1 << i;
        for j in 0..masks.len() {
            let mask = masks[j];
            if parents & !mask == 0 {
                if masks.len() >= limit {
                    return Ok(None);
                }
                masks.push(mask | (1 << i));
            }
        }
    }
    Ok(Some(masks))
}

// The last operation determines both the tool and the exit coordinate.
// Engagement, cutting and sheet loading are constant for these paths.
fn exact(machine: &Timing, ops: &[Operation]) -> Result<Option<Vec<usize>>, CncError> {
    let n = ops.len();
    if n == 0 {
        return Ok(Some(Vec::new()));
    }
    let required: Vec<usize> =
        ops.iter().map(|op| op.after.iter().fold(0, |bits, i| bits | (1 << i))).collect();
    let Some(masks) = subsets(&required)? else { return Ok(None) };
    // At most 2^14 reachable masks, even for strongly constrained larger jobs.
    let mut rows = vec![0u16; 1 << n];
    for (i, &mask) in masks.iter().enumerate() {
        rows[mask] = i as u16;
    }
    let base = |mask: usize| usize::from(rows[mask]) * n;
    let mut costs = vec![f64::INFINITY; masks.len() * n];
    let mut parents = vec![u8::MAX; masks.len() * n];
    for (i, op) in ops.iter().enumerate() {
        if required[i] == 0 {
            costs[base(1 << i) + i] = transition(machine, None, op);
        }
    }
    let links: Vec<Vec<f64>> =
        ops.iter().map(|p| ops.iter().map(|q| transition(machine, Some(p), q)).collect()).collect();
    let all = (1usize << n) - 1;
    for (idx, &mask) in masks.iter().enumerate().skip(1) {
        let mut pending = all ^ mask;
        while pending != 0 {
            let j = pending.trailing_zeros() as usize;
            pending &= pending - 1;
            if required[j] & !mask != 0 {
                continue;
            }
            let slot = base(mask | (1 << j)) + j;
            let mut previous = mask;
            while previous != 0 {
                let i = previous.trailing_zeros() as usize;
                previous &= previous - 1;
                let candidate = costs[idx * n + i] + links[i][j];
                if candidate < costs[slot] {
                    costs[slot] = candidate;
                    parents[slot] = i as u8;
                }
            }
        }
    }
    let mut mask = all;
    let mut last = (0..n)
        .filter(|i| costs[base(mask) + i].is_finite())
        .min_by(|a, b| costs[base(mask) + a].total_cmp(&costs[base(mask) + b]));
    let mut order = Vec::with_capacity(n);
    while let Some(i) = last {
        order.push(i);
        let parent = parents[base(mask) + i];
        last = (parent != u8::MAX).then_some(usize::from(parent));
        mask ^= 1 << i;
    }
    if mask != 0 {
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    order.reverse();
    Ok(Some(order))
}

// Interleave the two coordinates so a bounded range scan samples nearby
// points in both axes. The final ranking still uses calibrated motion time.
fn morton([x, y]: [u32; 2]) -> u64 {
    fn spread(v: u32) -> u64 {
        let mut x = u64::from(v);
        x = (x | x << 16) & 0x0000_ffff_0000_ffff;
        x = (x | x << 8) & 0x00ff_00ff_00ff_00ff;
        x = (x | x << 4) & 0x0f0f_0f0f_0f0f_0f0f;
        x = (x | x << 2) & 0x3333_3333_3333_3333;
        (x | x << 1) & 0x5555_5555_5555_5555
    }
    spread(x) | spread(y) << 1
}

const LOCAL_SEARCH_LIMIT: usize = 512;

// Store two keys per ready operation: global position and position within
// its tool. A tool change can be expensive even when other tools are closer.
#[derive(Default)]
struct Ready(std::collections::BTreeSet<(Option<usize>, u64, usize)>);

impl Ready {
    fn update(&mut self, i: usize, op: &Operation, insert: bool) {
        for tool in [None, Some(op.tool)] {
            let key = (tool, morton(op.start), i);
            if insert {
                self.0.insert(key);
            } else {
                self.0.remove(&key);
            }
        }
    }

    fn choose(
        &self,
        machine: &Timing,
        ops: &[Operation],
        prev: Option<&Operation>,
        group: bool,
    ) -> Option<usize> {
        let mut best = None;
        let mut visit = |&(_, _, i): &(_, _, usize)| {
            let op = &ops[i];
            let key = (group && machine.changed(prev, op), transition(machine, prev, op), i);
            if best.is_none_or(|old| key < old) {
                best = Some(key);
            }
        };
        if self.0.len() <= 64 || ops.len() <= LOCAL_SEARCH_LIMIT {
            self.0.iter().take(self.0.len() / 2).for_each(visit);
        } else {
            let pos = morton(prev.map_or_else(|| machine.home(), |op| op.end));
            let mut sample = |tool| {
                let pivot = (tool, pos, 0);
                self.0.range((tool, 0, 0)..pivot).rev().take(8).for_each(&mut visit);
                self.0.range(pivot..=(tool, u64::MAX, usize::MAX)).take(8).for_each(&mut visit);
            };
            sample(None);
            if let Some(tool) = prev.map(|op| op.tool).or(machine.profile.mounted_tool) {
                sample(Some(tool));
            }
        }
        best.map(|(_, _, i)| i)
    }
}

// Only compare operations whose prerequisites are complete. The original
// index breaks ties independently of the order in which they became ready.
fn greedy(
    machine: &Timing,
    ops: &[Operation],
    group: bool,
) -> Result<(Vec<usize>, bool), CncError> {
    let mut pending = Vec::with_capacity(ops.len());
    let mut children = vec![Vec::new(); ops.len()];
    let mut ready = Ready::default();
    for (i, op) in ops.iter().enumerate() {
        pending.push(op.after.len());
        if op.after.is_empty() {
            ready.update(i, op, true);
        }
        for &parent in &op.after {
            children[parent].push(i);
        }
    }
    let mut order = Vec::with_capacity(ops.len());
    let mut prev: Option<&Operation> = None;
    let mut forced = true;
    while order.len() < ops.len() {
        forced &= ready.0.len() == 2;
        let i = ready.choose(machine, ops, prev, group).ok_or(CncError::Cycle)?;
        ready.update(i, &ops[i], false);
        order.push(i);
        prev = Some(&ops[i]);
        for &child in &children[i] {
            pending[child] -= 1;
            if pending[child] == 0 {
                ready.update(child, &ops[child], true);
            }
        }
    }
    Ok((order, forced))
}

pub(super) fn score(
    machine: &Timing,
    ops: &[Operation],
    order: Vec<usize>,
    exact_order: bool,
) -> Result<Route, CncError> {
    let mut prev: Option<&Operation> = None;
    let mut tool_changes = 0;
    let mut rapid_distance = 0.;
    let mut rapid_seconds = 0.;
    for &i in &order {
        let op = &ops[i];
        let travel = machine.travel(prev, op);
        rapid_distance += travel;
        rapid_seconds += machine.rapid(travel);
        tool_changes += usize::from(machine.changed(prev, op));
        prev = Some(op);
    }
    let cutting_seconds: f64 = ops
        .iter()
        .map(|op| op.distance / machine.machine.tools[op.tool].feed_per_minute * 60.)
        .sum();
    if machine.profile.rapid_acceleration.is_none() {
        rapid_seconds = machine.rapid(rapid_distance);
    }
    let total_seconds = rapid_seconds
        + cutting_seconds
        + machine.machine.change_seconds * tool_changes as f64
        + machine.machine.engage_seconds * ops.len() as f64
        + if ops.is_empty() { 0. } else { machine.profile.load_seconds };
    if !total_seconds.is_finite() {
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    Ok(Route {
        order,
        tool_changes,
        rapid_distance,
        rapid_seconds,
        cutting_seconds,
        total_seconds,
        exact_order,
    })
}

// Move one independent operation or a run of up to three. An insertion
// before k preserves the DAG iff no external parent is at/after k and no
// external child is before k. Only three directed links change per move.
// Bound the number of O(n²) passes independently of the quality of the seed.
fn improve(machine: &Timing, ops: &[Operation], mut best: Route) -> Result<Route, CncError> {
    let n = ops.len();
    // Larger jobs compare the two spatial traversals directly. Neither
    // an all-pairs table nor a quadratic relocation pass is affordable.
    if n > LOCAL_SEARCH_LIMIT {
        return Ok(best);
    }
    let mut children = vec![Vec::new(); n];
    for (i, op) in ops.iter().enumerate() {
        for &p in &op.after {
            children[p].push(i);
        }
    }
    let mut links = vec![vec![0.; n + 1]; n + 1];
    for (i, row) in links.iter_mut().enumerate() {
        for (j, next) in ops.iter().enumerate() {
            row[j] = transition(machine, ops.get(i), next);
        }
    }
    for _ in 0..(600_000 / (n * n)).clamp(2, 64) {
        let order = &best.order;
        let mut pos = vec![0; n];
        for (p, &i) in order.iter().enumerate() {
            pos[i] = p;
        }
        let before = |p: usize| if p == 0 { n } else { order[p - 1] };
        let at = |p: usize| order.get(p).copied().unwrap_or(n);
        let mut gain = 0.;
        let mut selected = None;
        for first in 0..n {
            for end in first + 1..=(first + 3).min(n) {
                let mut lo = 0;
                let mut hi = n;
                for &id in &order[first..end] {
                    for &p in &ops[id].after {
                        if pos[p] < first {
                            lo = lo.max(pos[p] + 1);
                        }
                    }
                    for &c in &children[id] {
                        if pos[c] >= end {
                            hi = hi.min(pos[c]);
                        }
                    }
                }
                let (a, b, c, d) = (before(first), at(first), before(end), at(end));
                let saving = links[a][b] + links[c][d] - links[a][d];
                for k in (lo..first).chain(end + 1..=hi) {
                    let (u, v) = (before(k), at(k));
                    let delta = saving + links[u][v] - links[u][b] - links[c][v];
                    if delta > gain {
                        gain = delta;
                        selected = Some((first, end, k));
                    }
                }
            }
        }
        let Some((first, end, k)) = selected else { break };
        let mut next = best.order.clone();
        if k < first {
            next[k..end].rotate_right(end - first);
        } else {
            next[first..k].rotate_left(end - first);
        }
        let candidate = score(machine, ops, next, false)?;
        if candidate.total_seconds >= best.total_seconds {
            break;
        }
        best = candidate;
    }
    Ok(best)
}

pub(super) fn schedule(machine: &Timing, ops: &[Operation]) -> Result<Route, CncError> {
    if ops.len() <= 20
        && let Some(order) = exact(machine, ops)?
    {
        return score(machine, ops, order, true);
    }
    let (order, forced) = greedy(machine, ops, false)?;
    let fast = score(machine, ops, order, false)?;
    // A single ready operation at every step proves the order is unique.
    // No block move is legal, so there is no need for a transition matrix.
    if forced {
        return Ok(fast);
    }
    let (grouped, _) = greedy(machine, ops, true)?;
    if fast.order == grouped {
        return improve(machine, ops, fast);
    }
    let fast = improve(machine, ops, fast)?;
    let grouped = improve(machine, ops, score(machine, ops, grouped, false)?)?;
    Ok(if grouped.total_seconds < fast.total_seconds { grouped } else { fast })
}
