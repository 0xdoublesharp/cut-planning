use super::{CncError, Machine, Operation, Route, distance};

fn transition(machine: &Machine, prev: Option<&Operation>, next: &Operation) -> f64 {
    let change = prev.is_some_and(|p| p.tool != next.tool);
    let from = prev.map_or([0, 0], |p| p.end);
    distance(from, next.start) / machine.rapid_per_minute * 60.
        + if change { machine.change_seconds } else { 0. }
}

// Held-Karp on the open route. Cutting and engagement are constant over all
// permutations. O(n² 2^n) time, O(n 2^n) memory, n <= 12. The state records the
// last operation, so both the exit coordinate and loaded tool are known.
fn exact(machine: &Machine, ops: &[Operation]) -> Result<Vec<usize>, CncError> {
    let n = ops.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    let size = 1usize << n;
    let mut costs = vec![f64::INFINITY; size * n];
    let mut parents = vec![None; size * n];
    let required: Vec<usize> =
        ops.iter().map(|op| op.after.iter().fold(0, |bits, i| bits | (1 << i))).collect();
    for (i, op) in ops.iter().enumerate() {
        if required[i] == 0 {
            costs[(1 << i) * n + i] = transition(machine, None, op);
        }
    }
    for mask in 1..size {
        for (i, op) in ops.iter().enumerate() {
            let cost = costs[mask * n + i];
            if !cost.is_finite() {
                continue;
            }
            for (j, next) in ops.iter().enumerate() {
                if mask & (1 << j) != 0 || required[j] & mask != required[j] {
                    continue;
                }
                let slot = (mask | (1 << j)) * n + j;
                let candidate = cost + transition(machine, Some(op), next);
                if candidate < costs[slot] {
                    costs[slot] = candidate;
                    parents[slot] = Some(i);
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
        last = parents[mask * n + i];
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
fn greedy(machine: &Machine, ops: &[Operation], group: bool) -> Result<Vec<usize>, CncError> {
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
            let key = (
                group && prev.is_some_and(|p| p.tool != op.tool),
                transition(machine, prev, op),
                i,
            );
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

fn score(
    machine: &Machine,
    ops: &[Operation],
    order: Vec<usize>,
    exact_order: bool,
) -> Result<Route, CncError> {
    let mut prev: Option<&Operation> = None;
    let mut tool_changes = 0;
    let mut rapid_distance = 0.;
    for &i in &order {
        let op = &ops[i];
        rapid_distance += distance(prev.map_or([0, 0], |p| p.end), op.start);
        tool_changes += usize::from(prev.is_some_and(|p| p.tool != op.tool));
        prev = Some(op);
    }
    let cutting_seconds: f64 =
        ops.iter().map(|op| op.distance / machine.tools[op.tool].feed_per_minute * 60.).sum();
    let rapid_seconds = rapid_distance / machine.rapid_per_minute * 60.;
    let total_seconds = rapid_seconds
        + cutting_seconds
        + machine.change_seconds * tool_changes as f64
        + machine.engage_seconds * ops.len() as f64;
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

pub(super) fn schedule(machine: &Machine, ops: &[Operation]) -> Result<Route, CncError> {
    if ops.len() <= 12 {
        return score(machine, ops, exact(machine, ops)?, true);
    }
    let fast = score(machine, ops, greedy(machine, ops, false)?, false)?;
    let grouped = score(machine, ops, greedy(machine, ops, true)?, false)?;
    Ok(if grouped.total_seconds < fast.total_seconds { grouped } else { fast })
}
