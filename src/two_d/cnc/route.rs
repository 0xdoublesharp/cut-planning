use super::{CncError, Operation, Route, Timing, distance};

pub(super) fn transition(machine: &Timing, prev: Option<&Operation>, next: &Operation) -> f64 {
    let change = machine.changed(prev, next);
    let from = prev.map_or([0, 0], |p| p.end);
    machine.rapid(distance(from, next.start))
        + if change { machine.machine.change_seconds } else { 0. }
}

// Held-Karp on the open route. Cutting and engagement are constant over all
// permutations. O(n² 2^n) time, O(n 2^n) memory, n <= 14. The state records the
// last operation, so both the exit coordinate and loaded tool are known.
fn exact(machine: &Timing, ops: &[Operation]) -> Result<Vec<usize>, CncError> {
    let n = ops.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let size = 1usize << n;
    let mut costs = vec![f64::INFINITY; size * n];
    let mut parents = vec![u8::MAX; size * n];
    let required: Vec<usize> =
        ops.iter().map(|op| op.after.iter().fold(0, |bits, i| bits | (1 << i))).collect();
    for (i, op) in ops.iter().enumerate() {
        if required[i] == 0 {
            costs[(1 << i) * n + i] = transition(machine, None, op);
        }
    }
    // An edge recurs in many subsets. Evaluate its travel profile only once.
    let links: Vec<Vec<f64>> =
        ops.iter().map(|p| ops.iter().map(|q| transition(machine, Some(p), q)).collect()).collect();
    for mask in 1..size {
        for (i, row) in links.iter().enumerate() {
            let cost = costs[mask * n + i];
            if !cost.is_finite() {
                continue;
            }
            for (j, &leg) in row.iter().enumerate() {
                if mask & (1 << j) != 0 || required[j] & mask != required[j] {
                    continue;
                }
                let slot = (mask | (1 << j)) * n + j;
                let candidate = cost + leg;
                if candidate < costs[slot] {
                    costs[slot] = candidate;
                    parents[slot] = i as u8;
                }
            }
        }
    }
    let mut mask = size - 1;
    let mut last = (0..n)
        .filter(|i| costs[mask * n + i].is_finite())
        .min_by(|a, b| costs[mask * n + a].total_cmp(&costs[mask * n + b]));
    let mut order = Vec::with_capacity(n);
    while let Some(i) = last {
        order.push(i);
        let parent = parents[mask * n + i];
        last = (parent != u8::MAX).then_some(usize::from(parent));
        mask ^= 1 << i;
    }
    if mask != 0 {
        // Distinguish blocked prerequisites from a representable topology
        // whose transition costs overflowed.
        greedy(machine, ops, false)?;
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    order.reverse();
    Ok(order)
}

// O(n² + dependencies) time and O(n + dependencies) memory. Try both
// incremental cost and grouping by the mounted tool among ready operations.
fn greedy(machine: &Timing, ops: &[Operation], group: bool) -> Result<Vec<usize>, CncError> {
    let mut pending = Vec::with_capacity(ops.len());
    let mut children = vec![Vec::new(); ops.len()];
    for (i, op) in ops.iter().enumerate() {
        pending.push(op.after.len());
        for &parent in &op.after {
            children[parent].push(i);
        }
    }
    let mut order = Vec::with_capacity(ops.len());
    let mut prev: Option<&Operation> = None;
    while order.len() < ops.len() {
        let mut best = None;
        for (i, op) in ops.iter().enumerate() {
            if pending[i] != 0 {
                continue;
            }
            let key = (group && machine.changed(prev, op), transition(machine, prev, op), i);
            if best.is_none_or(|old| key < old) {
                best = Some(key);
            }
        }
        let (_, _, i) = best.ok_or(CncError::Cycle)?;
        order.push(i);
        prev = Some(&ops[i]);
        pending[i] = usize::MAX;
        for &child in &children[i] {
            pending[child] -= 1;
        }
    }
    Ok(order)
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
        let travel = distance(prev.map_or([0, 0], |p| p.end), op.start);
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
    if ops.len() <= 14 {
        return score(machine, ops, exact(machine, ops)?, true);
    }
    let fast = score(machine, ops, greedy(machine, ops, false)?, false)?;
    let grouped = score(machine, ops, greedy(machine, ops, true)?, false)?;
    let identical = fast.order == grouped.order;
    let fast = improve(machine, ops, fast)?;
    if identical {
        return Ok(fast);
    }
    let grouped = improve(machine, ops, grouped)?;
    Ok(if grouped.total_seconds < fast.total_seconds { grouped } else { fast })
}
