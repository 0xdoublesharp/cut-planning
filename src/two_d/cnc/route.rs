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
    // Pad each row so the minimum below runs on whole lanes. Operations outside
    // a subset stay infinite and need no membership test.
    let stride = n.next_multiple_of(LANES);
    let mut into = vec![f64::INFINITY; n * stride];
    for (j, row) in into.chunks_exact_mut(stride).enumerate() {
        for (link, op) in row.iter_mut().zip(ops) {
            *link = transition(machine, Some(op), &ops[j]);
        }
    }
    let mut costs = vec![f64::INFINITY; masks.len() * stride];
    let row = |mask: usize| usize::from(rows[mask]) * stride;
    let all = (1usize << n) - 1;
    for (idx, &mask) in masks.iter().enumerate() {
        let mut pending = all ^ mask;
        while pending != 0 {
            let j = pending.trailing_zeros() as usize;
            pending &= pending - 1;
            if required[j] & !mask != 0 {
                continue;
            }
            costs[row(mask | (1 << j)) + j] = if mask == 0 {
                transition(machine, None, &ops[j])
            } else {
                cheapest(&costs[idx * stride..][..stride], &into[j * stride..][..stride])
            };
        }
    }
    let mut mask = all;
    let mut last = (0..n)
        .filter(|i| costs[row(mask) + i].is_finite())
        .min_by(|a, b| costs[row(mask) + a].total_cmp(&costs[row(mask) + b]));
    let mut order = Vec::with_capacity(n);
    while let Some(j) = last {
        order.push(j);
        let cost = costs[row(mask) + j];
        mask ^= 1 << j;
        // Repeat the additions that produced this minimum to find its parent.
        last = (mask != 0)
            .then(|| (0..n).find(|&i| costs[row(mask) + i] + into[j * stride + i] == cost))
            .flatten();
    }
    if mask != 0 {
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    order.reverse();
    Ok(Some(order))
}

// Choose one option per operation together with the order. A state is the last
// option used, so this repeats the search above with a row per completed set and
// a column per option. Returns each operation with its option, in order.
pub(super) fn exact_choices(
    machine: &Timing,
    options: &[Vec<Operation>],
    ops: &[Operation],
) -> Result<Option<Vec<(usize, usize)>>, CncError> {
    const MAX_WORK: usize = 1 << 22;
    let n = ops.len();
    let all: Vec<(usize, usize, &Operation)> = options
        .iter()
        .enumerate()
        .flat_map(|(id, list)| list.iter().enumerate().map(move |(k, op)| (id, k, op)))
        .collect();
    // At most 64 options per path, so the square stays below the work limit.
    let width = all.len();
    if n > 20 {
        return Ok(None);
    }
    let required: Vec<usize> =
        ops.iter().map(|op| op.after.iter().fold(0, |bits, i| bits | (1 << i))).collect();
    let Some(masks) = subsets(&required)? else { return Ok(None) };
    if masks.len() > MAX_WORK / (width * width) {
        return Ok(None);
    }
    let mut rows = vec![0usize; 1 << n];
    for (i, &mask) in masks.iter().enumerate() {
        rows[mask] = i * width;
    }
    let cut = |op: &Operation| op.distance / machine.machine.tools[op.tool].feed_per_minute * 60.;
    let links: Vec<f64> = all
        .iter()
        .flat_map(|&(_, _, to)| {
            all.iter().map(move |&(_, _, from)| transition(machine, Some(from), to) + cut(to))
        })
        .collect();
    let mut costs = vec![f64::INFINITY; masks.len() * width];
    for &mask in &masks {
        for (j, &(id, _, op)) in all.iter().enumerate() {
            if mask & (1 << id) != 0 || required[id] & !mask != 0 {
                continue;
            }
            costs[rows[mask | (1 << id)] + j] = if mask == 0 {
                transition(machine, None, op) + cut(op)
            } else {
                cheapest(&costs[rows[mask]..][..width], &links[j * width..][..width])
            };
        }
    }
    let mut mask = (1usize << n) - 1;
    let mut last = (0..width)
        .filter(|j| costs[rows[mask] + j].is_finite())
        .min_by(|a, b| costs[rows[mask] + a].total_cmp(&costs[rows[mask] + b]));
    let mut order = Vec::with_capacity(n);
    while let Some(j) = last {
        let (id, option, _) = all[j];
        order.push((id, option));
        let cost = costs[rows[mask] + j];
        mask ^= 1 << id;
        last = (mask != 0)
            .then(|| (0..width).find(|&i| costs[rows[mask] + i] + links[j * width + i] == cost))
            .flatten();
    }
    if mask != 0 {
        return Err(CncError::InvalidParameter("total time overflow"));
    }
    order.reverse();
    Ok(Some(order))
}

const LANES: usize = 4;

fn cheapest(costs: &[f64], links: &[f64]) -> f64 {
    let mut best = [f64::INFINITY; LANES];
    for (a, b) in costs.as_chunks::<LANES>().0.iter().zip(links.as_chunks::<LANES>().0) {
        for k in 0..LANES {
            let sum = a[k] + b[k];
            best[k] = if sum < best[k] { sum } else { best[k] };
        }
    }
    // Rows padded to whole lanes leave nothing here.
    let rest = costs.as_chunks::<LANES>().1.iter().zip(links.as_chunks::<LANES>().1);
    rest.map(|(a, b)| a + b).chain(best).fold(f64::INFINITY, f64::min)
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

// Operations in a fixed order along one curve, optionally grouped by tool.
struct Sorted {
    entries: Vec<(usize, u64, usize)>,
    rank: Vec<usize>,
}

impl Sorted {
    fn new(entries: impl Iterator<Item = (usize, u64, usize)>) -> Self {
        let mut entries: Vec<_> = entries.collect();
        entries.sort_unstable();
        let mut rank = vec![0; entries.len()];
        for (r, &(_, _, id)) in entries.iter().enumerate() {
            rank[id] = r;
        }
        Self { entries, rank }
    }

    // First entry at or beyond the given position.
    fn find(&self, tool: usize, key: u64) -> usize {
        self.entries.partition_point(|&(t, k, _)| (t, k) < (tool, key))
    }

    fn gather(&self, mid: usize, radius: usize, tool: usize, out: &mut Vec<usize>) {
        let lo = mid.saturating_sub(radius);
        let hi = (mid + radius + 1).min(self.entries.len());
        out.extend(self.entries[lo..hi].iter().filter(|e| e.0 == tool).map(|e| e.2));
    }
}

// Curve positions never change while routing. Build the orders once and share
// them between both greedy passes and local search.
struct Index {
    start: Vec<[u64; 2]>,
    end: Vec<[u64; 2]>,
    home: [u64; 2],
    curves: [Sorted; 2],
    tools: [Sorted; 2],
    // Exits in curve order. Absent when every path returns to its entry.
    exits: Option<[Sorted; 2]>,
}

impl Index {
    fn new(machine: &Timing, ops: &[Operation]) -> Self {
        let spatial = Spatial::new(machine, ops);
        let start: Vec<_> = ops.iter().map(|op| spatial.keys(machine, op.start)).collect();
        let end: Vec<_> = ops.iter().map(|op| spatial.keys(machine, op.end)).collect();
        let sorted = |curve: usize, by_tool: bool| {
            Sorted::new(
                ops.iter()
                    .enumerate()
                    .map(|(i, op)| (if by_tool { op.tool } else { 0 }, start[i][curve], i)),
            )
        };
        Self {
            home: spatial.keys(machine, machine.home()),
            curves: [sorted(0, false), sorted(1, false)],
            tools: [sorted(0, true), sorted(1, true)],
            exits: (start != end).then(|| {
                [0, 1].map(|curve| {
                    Sorted::new(end.iter().enumerate().map(|(i, keys)| (0, keys[curve], i)))
                })
            }),
            start,
            end,
        }
    }
}

// A set of ranks with summary words, so the nearest member on either side of a
// position takes one step per level. Three levels cover the operation limit.
struct Ranks {
    levels: Vec<Vec<u64>>,
}

impl Ranks {
    fn new(n: usize) -> Self {
        let mut levels = vec![vec![0u64; n.div_ceil(64)]];
        let mut words = levels[0].len();
        while words > 1 {
            words = words.div_ceil(64);
            levels.push(vec![0; words]);
        }
        Self { levels }
    }

    fn insert(&mut self, mut i: usize) {
        for level in &mut self.levels {
            level[i / 64] |= 1 << (i % 64);
            i /= 64;
        }
    }

    fn remove(&mut self, mut i: usize) {
        for level in &mut self.levels {
            level[i / 64] &= !(1 << (i % 64));
            if level[i / 64] != 0 {
                break;
            }
            i /= 64;
        }
    }

    // Smallest member at or above a position.
    fn next(&self, mut i: usize) -> Option<usize> {
        for (depth, level) in self.levels.iter().enumerate() {
            let bits = level.get(i / 64)? & (u64::MAX << (i % 64));
            if bits != 0 {
                let found = i / 64 * 64 + bits.trailing_zeros() as usize;
                return Some(
                    self.levels[..depth].iter().rev().fold(found, |word, level| {
                        word * 64 + level[word].trailing_zeros() as usize
                    }),
                );
            }
            i = i / 64 + 1;
        }
        None
    }

    // Largest member strictly below a position.
    fn previous(&self, mut i: usize) -> Option<usize> {
        for (depth, level) in self.levels.iter().enumerate() {
            let last = i.checked_sub(1)?;
            let bits = level[last / 64] & (u64::MAX >> (63 - last % 64));
            if bits != 0 {
                let found = last / 64 * 64 + 63 - bits.leading_zeros() as usize;
                return Some(self.levels[..depth].iter().rev().fold(found, |word, level| {
                    word * 64 + 63 - level[word].leading_zeros() as usize
                }));
            }
            i = last / 64;
        }
        None
    }
}

// Ready operations by curve rank. Large jobs also track the shifted curve so
// spatial lookups do not miss across quadrant boundaries, and each tool alone.
struct Ready<'a> {
    index: &'a Index,
    curves: [Ranks; 2],
    tools: [Ranks; 2],
    count: usize,
    sampled: bool,
}

impl<'a> Ready<'a> {
    fn new(index: &'a Index) -> Self {
        let n = index.start.len();
        let sampled = n > EXACT_NN_LIMIT;
        let ranks = |used: bool| Ranks::new(if used { n } else { 0 });
        Self {
            index,
            curves: [ranks(true), ranks(sampled)],
            tools: [ranks(sampled), ranks(sampled)],
            count: 0,
            sampled,
        }
    }

    fn update(&mut self, i: usize, insert: bool) {
        let index = self.index;
        let set = |ranks: &mut Ranks, order: &Sorted| {
            if insert { ranks.insert(order.rank[i]) } else { ranks.remove(order.rank[i]) }
        };
        set(&mut self.curves[0], &index.curves[0]);
        if self.sampled {
            set(&mut self.curves[1], &index.curves[1]);
            set(&mut self.tools[0], &index.tools[0]);
            set(&mut self.tools[1], &index.tools[1]);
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
        last: Option<usize>,
        group: bool,
    ) -> Option<usize> {
        const SAMPLE: usize = 12;
        let prev = last.map(|i| &ops[i]);
        let mut best = None;
        let mut visit = |i: usize| {
            let op = &ops[i];
            let key = (group && machine.changed(prev, op), transition(machine, prev, op), i);
            if best.is_none_or(|old| key < old) {
                best = Some(key);
            }
        };
        if self.count <= 64 || !self.sampled {
            let mut rank = self.curves[0].next(0);
            while let Some(r) = rank {
                visit(self.index.curves[0].entries[r].2);
                rank = self.curves[0].next(r + 1);
            }
        } else {
            let keys = last.map_or(self.index.home, |i| self.index.end[i]);
            let mut sample = |ranks: &Ranks, order: &Sorted, tool: usize, key: u64| {
                let pivot = order.find(tool, key);
                let mut take = |mut rank: Option<usize>, step: &dyn Fn(usize) -> Option<usize>| {
                    for _ in 0..SAMPLE {
                        let Some(r) = rank else { break };
                        let (t, _, id) = order.entries[r];
                        if t != tool {
                            break;
                        }
                        visit(id);
                        rank = step(r);
                    }
                };
                take(ranks.previous(pivot), &|r| ranks.previous(r));
                take(ranks.next(pivot), &|r| ranks.next(r + 1));
            };
            let active = prev.map(|op| op.tool).or(machine.profile.mounted_tool);
            for (curve, &key) in keys.iter().enumerate() {
                sample(&self.curves[curve], &self.index.curves[curve], 0, key);
                if let Some(tool) = active {
                    sample(&self.tools[curve], &self.index.tools[curve], tool, key);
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
    index: &Index,
    group: bool,
) -> Result<(Vec<usize>, bool), CncError> {
    let mut pending = Vec::with_capacity(ops.len());
    let mut ready = Ready::new(index);
    for (i, op) in ops.iter().enumerate() {
        pending.push(op.after.len());
        if op.after.is_empty() {
            ready.update(i, true);
        }
    }
    let mut order = Vec::with_capacity(ops.len());
    let mut forced = true;
    while order.len() < ops.len() {
        forced &= ready.count == 1;
        let i = ready.choose(machine, ops, order.last().copied(), group).ok_or(CncError::Cycle)?;
        ready.update(i, false);
        order.push(i);
        for &child in children.of(i) {
            pending[child] -= 1;
            if pending[child] == 0 {
                ready.update(child, true);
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

// First-improvement Or-opt (runs of 1..=3) and symmetric 2-opt with spatial
// candidate lists and don't-look bits. Scales smoothly past 512 operations
// without allocating an O(n²) transition matrix.
fn improve(
    machine: &Timing,
    ops: &[Operation],
    children: &Children,
    index: &Index,
    best: Route,
) -> Result<Route, CncError> {
    const WORK_BUDGET: usize = 600_000;
    const MAX_SPAN: usize = 2_048;
    const MAX_REV: usize = 256;
    const RADIUS: usize = 8;
    const EPS: f64 = 1e-9;

    let n = ops.len();
    let [curve0, curve1] = &index.curves;
    let by_tool = &index.tools[0];
    // Operations starting near the exit of the given operation.
    let near_exit = |id: usize, out: &mut Vec<usize>| {
        curve0.gather(curve0.find(0, index.end[id][0]), RADIUS, 0, out);
        curve1.gather(curve1.find(0, index.end[id][1]), RADIUS, 0, out);
    };
    let near_entry = |id: usize, out: &mut Vec<usize>| {
        curve0.gather(curve0.rank[id], RADIUS, 0, out);
        curve1.gather(curve1.rank[id], RADIUS, 0, out);
    };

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
                near_entry(b, &mut base_nbrs);
                // A block also fits after an operation that exits near its entry.
                for (curve, exits) in index.exits.iter().flatten().enumerate() {
                    let mid = exits.find(0, index.start[b][curve]);
                    exits.gather(mid, RADIUS, 0, &mut base_nbrs);
                }
                by_tool.gather(by_tool.rank[b], RADIUS, ops[b].tool, &mut base_nbrs);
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
                    if c != b || index.end[c] != index.start[c] {
                        near_exit(c, &mut neighbors);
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
                if index.end[a] == index.start[a] {
                    near_entry(a, &mut neighbors);
                } else {
                    near_exit(a, &mut neighbors);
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
    let index = Index::new(machine, ops);
    let (order, forced) = greedy(machine, ops, &children, &index, false)?;
    let fast = score(machine, ops, order, false)?;
    // A single ready operation at every step proves the order is unique.
    // No block move is legal, so there is no need for local search.
    if forced {
        return Ok(fast);
    }
    let (grouped, _) = greedy(machine, ops, &children, &index, true)?;
    if fast.order == grouped {
        return improve(machine, ops, &children, &index, fast);
    }
    let fast = improve(machine, ops, &children, &index, fast)?;
    let grouped = improve(machine, ops, &children, &index, score(machine, ops, grouped, false)?)?;
    Ok(if grouped.total_seconds < fast.total_seconds { grouped } else { fast })
}

#[test]
fn rank_neighbors_match_an_ordered_set_across_every_level() {
    for n in [1usize, 63, 64, 65, 4096, 4097, 250_000] {
        let mut ranks = Ranks::new(n);
        let mut expected = std::collections::BTreeSet::new();
        assert_eq!((ranks.next(0), ranks.previous(n)), (None, None));
        let mut value = 1usize;
        for step in 0..600usize {
            value = value.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let i = [(value >> 8) % n, 0, n - 1, 64.min(n - 1)][(step % 9).saturating_sub(5)];
            if expected.remove(&i) {
                ranks.remove(i);
            } else {
                expected.insert(i);
                ranks.insert(i);
            }
            for at in [0, i, i + 1, (value >> 12) % (n + 1), n] {
                assert_eq!(ranks.next(at), expected.range(at..).next().copied());
                assert_eq!(ranks.previous(at), expected.range(..at).next_back().copied());
            }
        }
    }
}
