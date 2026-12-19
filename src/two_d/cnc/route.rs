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

const EXACT_NN_LIMIT: usize = 512;

struct Children {
    offsets: Vec<usize>,
    edges: Vec<usize>,
}

impl Children {
    fn new(ops: &[Operation]) -> Self {
        let n = ops.len();
        let mut offsets = vec![0usize; n + 1];
        for op in ops {
            for &parent in &op.after {
                offsets[parent + 1] += 1;
            }
        }
        for i in 0..n {
            offsets[i + 1] += offsets[i];
        }
        let mut edges = vec![0usize; offsets[n]];
        let mut cursor = offsets[..n].to_vec();
        for (i, op) in ops.iter().enumerate() {
            for &parent in &op.after {
                edges[cursor[parent]] = i;
                cursor[parent] += 1;
            }
        }
        Self { offsets, edges }
    }

    fn of(&self, i: usize) -> &[usize] {
        &self.edges[self.offsets[i]..self.offsets[i + 1]]
    }
}

// Normalize physical coordinates with preserved aspect ratio so Z-order curves
// stay isotropic even on non-square sheets or rank-indexed precision axes.
// A second curve shifted by half the range bridges power-of-two quadrant seams.
struct Spatial {
    min: [f64; 2],
    scale: f64,
}

impl Spatial {
    fn new(machine: &Timing, ops: &[Operation]) -> Self {
        let home = machine.coords(machine.home());
        let (mut min, mut max) = (home, home);
        for op in ops {
            for p in [machine.coords(op.start), machine.coords(op.end)] {
                min[0] = min[0].min(p[0]);
                min[1] = min[1].min(p[1]);
                max[0] = max[0].max(p[0]);
                max[1] = max[1].max(p[1]);
            }
        }
        let span = (max[0] - min[0]).max(max[1] - min[1]);
        let scale = (span > 0. && span.is_finite())
            .then(|| f64::from(1u32 << 30) / span)
            .filter(|s| s.is_finite())
            .unwrap_or(0.);
        Self { min, scale }
    }

    fn keys(&self, machine: &Timing, point: [u32; 2]) -> [u64; 2] {
        let [x, y] = machine.coords(point);
        let nx = (((x - self.min[0]) * self.scale) as u32).min(1 << 30);
        let ny = (((y - self.min[1]) * self.scale) as u32).min(1 << 30);
        const SHIFT: u32 = 1 << 29;
        [morton([nx, ny]), morton([nx + SHIFT, ny + SHIFT])]
    }
}

// Store global and per-tool keys per ready operation. Large jobs also index
// the shifted curve so spatial lookups do not miss across quadrant boundaries.
struct Ready {
    entries: std::collections::BTreeSet<(u8, Option<usize>, u64, usize)>,
    count: usize,
    two_curves: bool,
}

impl Ready {
    fn new(two_curves: bool) -> Self {
        Self { entries: std::collections::BTreeSet::new(), count: 0, two_curves }
    }

    fn update(&mut self, i: usize, op: &Operation, keys: [u64; 2], insert: bool) {
        let curves = if self.two_curves { 2 } else { 1 };
        for (curve, &pos_key) in keys.iter().enumerate().take(curves) {
            for tool in [None, Some(op.tool)] {
                let key = (curve as u8, tool, pos_key, i);
                if insert {
                    self.entries.insert(key);
                } else {
                    self.entries.remove(&key);
                }
            }
        }
        if insert {
            self.count += 1;
        } else {
            self.count -= 1;
        }
    }

    fn choose(
        &self,
        machine: &Timing,
        ops: &[Operation],
        spatial: &Spatial,
        prev: Option<&Operation>,
        group: bool,
    ) -> Option<usize> {
        let mut best = None;
        let mut visit = |&(_, _, _, i): &(u8, Option<usize>, u64, usize)| {
            let op = &ops[i];
            let key = (group && machine.changed(prev, op), transition(machine, prev, op), i);
            if best.is_none_or(|old| key < old) {
                best = Some(key);
            }
        };
        if self.count <= 64 || !self.two_curves {
            self.entries.range((0, None, 0, 0)..=(0, None, u64::MAX, usize::MAX)).for_each(visit);
        } else {
            let pos = spatial.keys(machine, prev.map_or_else(|| machine.home(), |op| op.end));
            let mut sample = |curve: usize, tool: Option<usize>| {
                let pivot = (curve as u8, tool, pos[curve], 0);
                self.entries
                    .range((curve as u8, tool, 0, 0)..pivot)
                    .rev()
                    .take(12)
                    .for_each(&mut visit);
                self.entries
                    .range(pivot..=(curve as u8, tool, u64::MAX, usize::MAX))
                    .take(12)
                    .for_each(&mut visit);
            };
            let active = prev.map(|op| op.tool).or(machine.profile.mounted_tool);
            for curve in 0..2 {
                sample(curve, None);
                if let Some(tool) = active {
                    sample(curve, Some(tool));
                }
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
    children: &Children,
    spatial: &Spatial,
    start_keys: &[[u64; 2]],
    group: bool,
) -> Result<(Vec<usize>, bool), CncError> {
    let mut pending = Vec::with_capacity(ops.len());
    let mut ready = Ready::new(ops.len() > EXACT_NN_LIMIT);
    for (i, op) in ops.iter().enumerate() {
        pending.push(op.after.len());
        if op.after.is_empty() {
            ready.update(i, op, start_keys[i], true);
        }
    }
    let mut order = Vec::with_capacity(ops.len());
    let mut prev: Option<&Operation> = None;
    let mut forced = true;
    while order.len() < ops.len() {
        forced &= ready.count == 1;
        let i = ready.choose(machine, ops, spatial, prev, group).ok_or(CncError::Cycle)?;
        ready.update(i, &ops[i], start_keys[i], false);
        order.push(i);
        prev = Some(&ops[i]);
        for &child in children.of(i) {
            pending[child] -= 1;
            if pending[child] == 0 {
                ready.update(child, &ops[child], start_keys[child], true);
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

fn gather_at(sorted: &[usize], mid: usize, radius: usize, out: &mut Vec<usize>) {
    let lo = mid.saturating_sub(radius);
    let hi = (mid + radius + 1).min(sorted.len());
    out.extend_from_slice(&sorted[lo..hi]);
}

fn gather_tool_at(
    sorted: &[(usize, u64, usize)],
    mid: usize,
    tool: usize,
    radius: usize,
    out: &mut Vec<usize>,
) {
    let lo = mid.saturating_sub(radius);
    let hi = (mid + radius + 1).min(sorted.len());
    for &(t, _, id) in &sorted[lo..hi] {
        if t == tool {
            out.push(id);
        }
    }
}

// First-improvement Or-opt (runs of 1..=3) and symmetric 2-opt with spatial
// candidate lists and don't-look bits. Scales smoothly past 512 operations
// without allocating an O(n²) transition matrix.
fn improve(
    machine: &Timing,
    ops: &[Operation],
    children: &Children,
    spatial: &Spatial,
    start_keys: &[[u64; 2]],
    best: Route,
) -> Result<Route, CncError> {
    const WORK_BUDGET: usize = 600_000;
    const MAX_SPAN: usize = 2_048;
    const MAX_REV: usize = 256;
    const RADIUS: usize = 8;
    const EPS: f64 = 1e-9;

    let n = ops.len();
    let end_keys: Vec<[u64; 2]> = ops.iter().map(|op| spatial.keys(machine, op.end)).collect();
    let mut k0_pairs: Vec<(u64, usize)> = (0..n).map(|i| (start_keys[i][0], i)).collect();
    k0_pairs.sort_unstable();
    let by_k0: Vec<usize> = k0_pairs.iter().map(|&(_, i)| i).collect();
    let mut rank0 = vec![0usize; n];
    for (r, &id) in by_k0.iter().enumerate() {
        rank0[id] = r;
    }

    let mut k1_pairs: Vec<(u64, usize)> = (0..n).map(|i| (start_keys[i][1], i)).collect();
    k1_pairs.sort_unstable();
    let by_k1: Vec<usize> = k1_pairs.iter().map(|&(_, i)| i).collect();
    let mut rank1 = vec![0usize; n];
    for (r, &id) in by_k1.iter().enumerate() {
        rank1[id] = r;
    }

    let mut by_tool: Vec<(usize, u64, usize)> =
        (0..n).map(|i| (ops[i].tool, start_keys[i][0], i)).collect();
    by_tool.sort_unstable();
    let mut rank_tool = vec![0usize; n];
    for (r, &(_, _, id)) in by_tool.iter().enumerate() {
        rank_tool[id] = r;
    }

    let link = |a: usize, b: usize| -> f64 {
        if b == n { 0. } else { transition(machine, (a < n).then(|| &ops[a]), &ops[b]) }
    };

    let mut order = best.order.clone();
    let mut pos = vec![0usize; n];
    for (p, &id) in order.iter().enumerate() {
        pos[id] = p;
    }
    // edge_before[p] caches link(before(p), at(p)) for p in 0..=n.
    let mut edge_before = vec![0.; n + 1];
    for p in 0..n {
        let prev = if p == 0 { n } else { order[p - 1] };
        edge_before[p] = link(prev, order[p]);
    }

    let mut active = vec![true; n + 1];
    let mut base_nbrs = Vec::with_capacity(RADIUS * 8);
    let mut neighbors = Vec::with_capacity(RADIUS * 16);
    let mut seen = vec![0u32; n + 1];
    let mut stamp = 0u32;
    let mut work = 0usize;
    let mut changed = false;

    'sweeps: loop {
        let mut sweep_improved = false;
        for first in 0..n {
            if work >= WORK_BUDGET {
                break 'sweeps;
            }
            let b = order[first];
            if !active[b] {
                continue;
            }
            let mut moved = false;
            if n > 128 {
                base_nbrs.clear();
                gather_at(&by_k0, rank0[b], RADIUS, &mut base_nbrs);
                gather_at(&by_k1, rank1[b], RADIUS, &mut base_nbrs);
                gather_tool_at(&by_tool, rank_tool[b], ops[b].tool, RADIUS, &mut base_nbrs);
            }
            // Or-opt: relocate a block of 1..=3 operations to its best DAG-legal position.
            for end in first + 1..=(first + 3).min(n) {
                let mut lo = 0;
                let mut hi = n;
                for &id in &order[first..end] {
                    for &p in &ops[id].after {
                        if pos[p] < first {
                            lo = lo.max(pos[p] + 1);
                        }
                    }
                    for &c in children.of(id) {
                        if pos[c] >= end {
                            hi = hi.min(pos[c]);
                        }
                    }
                }
                let a = if first == 0 { n } else { order[first - 1] };
                let c = order[end - 1];
                let d = order.get(end).copied().unwrap_or(n);
                let saving = edge_before[first] + edge_before[end] - link(a, d);

                let mut gain = EPS * (edge_before[first] + edge_before[end]).max(1.);
                let mut best_k = None;
                let mut eval = |k: usize| {
                    work += 1;
                    let u = if k == 0 { n } else { order[k - 1] };
                    let v = order.get(k).copied().unwrap_or(n);
                    let delta = saving + edge_before[k] - link(u, b) - link(c, v);
                    let floor = gain.max(
                        EPS * (edge_before[first] + edge_before[end] + edge_before[k]).max(1.),
                    );
                    if delta > floor {
                        gain = delta;
                        best_k = Some(k);
                    }
                };
                if n <= 128 {
                    for k in (lo..first).chain(end + 1..=hi) {
                        eval(k);
                    }
                } else {
                    stamp = stamp.wrapping_add(1);
                    let span_lo = lo.max(first.saturating_sub(MAX_SPAN));
                    let span_hi = hi.min(end.saturating_add(MAX_SPAN));
                    neighbors.clear();
                    neighbors.extend_from_slice(&base_nbrs);
                    if c != b || end_keys[c] != start_keys[c] {
                        let m0 = k0_pairs.partition_point(|&(k, _)| k < end_keys[c][0]);
                        let m1 = k1_pairs.partition_point(|&(k, _)| k < end_keys[c][1]);
                        gather_at(&by_k0, m0, RADIUS, &mut neighbors);
                        gather_at(&by_k1, m1, RADIUS, &mut neighbors);
                    }
                    let mut try_k = |k: usize| {
                        if k >= span_lo
                            && k <= span_hi
                            && (k < first || k > end)
                            && seen[k] != stamp
                        {
                            seen[k] = stamp;
                            eval(k);
                        }
                    };
                    for &nbr in &neighbors {
                        let p = pos[nbr];
                        try_k(p);
                        try_k(p + 1);
                    }
                    try_k(span_lo);
                    try_k(span_hi);
                }
                if let Some(k) = best_k {
                    let u = if k == 0 { n } else { order[k - 1] };
                    let v = order.get(k).copied().unwrap_or(n);
                    let (lo_rot, hi_rot) = if k < first {
                        order[k..end].rotate_right(end - first);
                        (k, end)
                    } else {
                        order[first..k].rotate_left(end - first);
                        (first, k)
                    };
                    for p in lo_rot..hi_rot {
                        pos[order[p]] = p;
                    }
                    for p in lo_rot..=hi_rot.min(n - 1) {
                        let prev = if p == 0 { n } else { order[p - 1] };
                        edge_before[p] = link(prev, order[p]);
                    }
                    work += hi_rot - lo_rot;
                    for id in [a, b, c, d, u, v] {
                        active[id] = true;
                    }
                    moved = true;
                    changed = true;
                    sweep_improved = true;
                    break;
                }
            }
            // Symmetric 2-opt: reverse a closed/point sub-path with no internal edges.
            if !moved && first + 2 < n {
                let a = b;
                let next_op = order[first + 1];
                let edge_ab = edge_before[first + 1];
                neighbors.clear();
                if end_keys[a] == start_keys[a] {
                    gather_at(&by_k0, rank0[a], RADIUS, &mut neighbors);
                    gather_at(&by_k1, rank1[a], RADIUS, &mut neighbors);
                } else {
                    let m0 = k0_pairs.partition_point(|&(k, _)| k < end_keys[a][0]);
                    let m1 = k1_pairs.partition_point(|&(k, _)| k < end_keys[a][1]);
                    gather_at(&by_k0, m0, RADIUS, &mut neighbors);
                    gather_at(&by_k1, m1, RADIUS, &mut neighbors);
                }
                let mut gain = EPS * edge_ab.max(1.);
                let mut best_j = None;
                for &nbr in &neighbors {
                    let j = pos[nbr];
                    if j <= first + 1 || j - first > MAX_REV {
                        continue;
                    }
                    work += 1;
                    let c = order[j];
                    let d = order.get(j + 1).copied().unwrap_or(n);
                    let delta = edge_ab + edge_before[j + 1] - link(a, c) - link(next_op, d);
                    let floor = gain.max(EPS * (edge_ab + edge_before[j + 1]).max(1.));
                    if delta > floor
                        && order[first + 1..=j].iter().all(|&id| {
                            ops[id].start == ops[id].end
                                && ops[id].after.iter().all(|&p| pos[p] <= first)
                        })
                    {
                        gain = delta;
                        best_j = Some(j);
                    }
                }
                if let Some(j) = best_j {
                    let c = order[j];
                    let d = order.get(j + 1).copied().unwrap_or(n);
                    order[first + 1..=j].reverse();
                    for p in first + 1..=j {
                        pos[order[p]] = p;
                    }
                    for p in first + 1..=(j + 1).min(n - 1) {
                        edge_before[p] = link(order[p - 1], order[p]);
                    }
                    work += j - first;
                    for id in [a, next_op, c, d] {
                        active[id] = true;
                    }
                    moved = true;
                    changed = true;
                    sweep_improved = true;
                }
            }
            if !moved {
                active[order[first]] = false;
            }
        }
        if !sweep_improved {
            break;
        }
    }

    if !changed {
        return Ok(best);
    }
    let candidate = score(machine, ops, order, false)?;
    Ok(std::cmp::min_by(candidate, best, |a, b| a.total_seconds.total_cmp(&b.total_seconds)))
}

pub(super) fn schedule(machine: &Timing, ops: &[Operation]) -> Result<Route, CncError> {
    if ops.len() <= 20
        && let Some(order) = exact(machine, ops)?
    {
        return score(machine, ops, order, true);
    }
    let children = Children::new(ops);
    let spatial = Spatial::new(machine, ops);
    let start_keys: Vec<[u64; 2]> = ops.iter().map(|op| spatial.keys(machine, op.start)).collect();
    let (order, forced) = greedy(machine, ops, &children, &spatial, &start_keys, false)?;
    let fast = score(machine, ops, order, false)?;
    // A single ready operation at every step proves the order is unique.
    // No block move is legal, so there is no need for local search.
    if forced {
        return Ok(fast);
    }
    let (grouped, _) = greedy(machine, ops, &children, &spatial, &start_keys, true)?;
    if fast.order == grouped {
        return improve(machine, ops, &children, &spatial, &start_keys, fast);
    }
    let fast = improve(machine, ops, &children, &spatial, &start_keys, fast)?;
    let grouped = improve(
        machine,
        ops,
        &children,
        &spatial,
        &start_keys,
        score(machine, ops, grouped, false)?,
    )?;
    Ok(if grouped.total_seconds < fast.total_seconds { grouped } else { fast })
}
