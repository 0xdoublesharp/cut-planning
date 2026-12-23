//! Path choices are restricted to caller-approved tools and directions.
use super::*;
use std::collections::BTreeMap;

/// A compensated path in sheet coordinates. A closed path may start at any vertex.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Contour {
    /// Vertices. Omit a repeated closing point.
    pub points: Vec<[u32; 2]>,
    /// Set for a loop, including its last-to-first edge.
    pub closed: bool,
    /// Explicit permission to traverse an open path backwards.
    pub reversible: bool,
    /// Approved tools with identical compensation for this geometry.
    pub tools: Vec<usize>,
    /// Original contour indices to complete beforehand.
    pub after: Vec<usize>,
    /// One physical pass for a pair of identical, reversible, two-point paths.
    /// Equal IDs assert matching depth, compensation and process.
    pub common_line: Option<String>,
}

/// Resolved path and membership in the original job.
#[derive(Clone, Debug, Serialize)]
pub struct PlannedPath {
    /// Input contour indices executed by this path.
    pub sources: Vec<usize>,
    /// Ordered vertices with the closing edge explicit.
    pub points: Vec<[u32; 2]>,
    /// Tool and dependencies indexed into the resolved paths.
    pub operation: Operation,
}

/// One sheet of resolved paths. Execute indices in route order.
#[derive(Clone, Debug, Serialize)]
pub struct ContourPlan {
    /// Paths ordered by first source appearance.
    pub paths: Vec<PlannedPath>,
    /// Exactness applies to the chosen operations only.
    pub route: Route,
    /// Duplicate length removed by approved common lines.
    pub saved_distance: f64,
}

pub(super) fn check_budget(
    paths: usize,
    vertices: impl FnOnce() -> usize,
    reason: &'static str,
) -> Result<(), CncError> {
    if paths > super::MAX_OPERATIONS || vertices() > 4_000_000 {
        return Err(CncError::InvalidParameter(reason));
    }
    Ok(())
}

// Bound the Cartesian product before allocating it. Retain every approved
// tool, sampling fewer entries only on sheets with many resolved paths.
const MAX_CHOICES: usize = 8 * MAX_OPERATIONS;

fn choices(c: &Contour, path_count: usize) -> Vec<Operation> {
    let n = c.points.len();
    let mut length = c.points.windows(2).map(|p| distance(p[0], p[1])).sum::<f64>();
    if c.closed {
        length += distance(c.points[0], c.points[n - 1]);
    } else if n > 2 {
        // Rounding can put a sum of collinear segments just below the chord.
        length = length.max(distance(c.points[0], c.points[n - 1]));
    }
    let entries = if c.closed {
        n.min(8)
    } else if c.reversible {
        2
    } else {
        1
    };
    let entries = entries.min(MAX_CHOICES / path_count / c.tools.len());
    let mut result = Vec::with_capacity(entries * c.tools.len());
    for &tool in &c.tools {
        for i in 0..entries {
            let (start, end) = if c.closed {
                let p = c.points[i * n / entries];
                (p, p)
            } else if i == 1 {
                (c.points[n - 1], c.points[0])
            } else {
                (c.points[0], c.points[n - 1])
            };
            result.push(Operation { tool, start, end, distance: length, after: Vec::new() });
        }
    }
    result
}

// Shortest path through one layer of approved choices per operation, for a
// fixed topological order. Include feed time because the tool may change.
fn select(t: &Timing, options: &[Vec<Operation>], order: &[usize], ops: &mut [Operation]) {
    let mut offsets = Vec::with_capacity(order.len());
    let mut parents = Vec::with_capacity(order.iter().map(|&id| options[id].len()).sum());
    let mut costs: Vec<f64> = Vec::with_capacity(64);
    let mut next = Vec::with_capacity(64);
    for (k, &id) in order.iter().enumerate() {
        next.clear();
        offsets.push(parents.len());
        for op in &options[id] {
            let (prev, cost) = if k == 0 {
                (0, route::transition(t, None, op))
            } else {
                options[order[k - 1]]
                    .iter()
                    .enumerate()
                    .map(|(j, p)| (j, costs[j] + route::transition(t, Some(p), op)))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .expect("nonempty choices")
            };
            next.push(cost + op.distance / t.machine.tools[op.tool].feed_per_minute * 60.);
            // At most eight approved tools times eight sampled entries.
            parents.push(prev as u8);
        }
        std::mem::swap(&mut costs, &mut next);
    }
    let cheapest = costs.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1));
    let mut choice = cheapest.map_or(0, |(i, _)| i);
    for (k, &id) in order.iter().enumerate().rev() {
        let after = std::mem::take(&mut ops[id].after);
        ops[id] = Operation { after, ..options[id][choice].clone() };
        choice = usize::from(parents[offsets[k] + choice]);
    }
}

// Pick one approved option per operation and an order for them. The operations
// start on their first option and only leave it to save time. Small jobs are
// solved exactly over every option. Otherwise alternate tool selection for a
// fixed order with bounded reordering.
pub(super) fn optimize(
    t: &Timing,
    options: &[Vec<Operation>],
    ops: &mut Vec<Operation>,
) -> Result<Route, CncError> {
    if options.iter().all(|o| o.len() == 1) {
        return route::schedule(t, ops);
    }
    let adopt = |(route, chosen): (Route, Vec<Operation>), best: Route, ops: &mut Vec<_>| {
        if route.total_seconds < best.total_seconds {
            *ops = chosen;
            route
        } else {
            best
        }
    };
    if let Some(choices) = route::exact_choices(t, options, ops)? {
        let best = route::schedule(t, ops)?;
        let mut chosen = ops.clone();
        for &(id, option) in &choices {
            let after = std::mem::take(&mut chosen[id].after);
            chosen[id] = Operation { after, ..options[id][option].clone() };
        }
        let order = choices.into_iter().map(|(id, _)| id).collect();
        return Ok(adopt((route::score(t, &chosen, order, true)?, chosen), best, ops));
    }
    let best = alternate(t, options, ops)?;
    // Alternation tends to keep the tools it started with, so also start from the
    // fastest approved tool for each path.
    let feed = |op: &Operation| t.machine.tools[op.tool].feed_per_minute;
    if ops.len() > MULTISTART_LIMIT || options.iter().all(|o| o.iter().all(|c| c.tool == o[0].tool))
    {
        return Ok(best);
    }
    let fastest = |(op, list): (&Operation, &Vec<Operation>)| {
        let option = list.iter().rev().max_by(|a, b| feed(a).total_cmp(&feed(b))).unwrap_or(op);
        Operation { after: op.after.clone(), ..option.clone() }
    };
    let mut start: Vec<_> = ops.iter().zip(options).map(fastest).collect();
    let route = alternate(t, options, &mut start)?;
    Ok(adopt((route, start), best, ops))
}

const MULTISTART_LIMIT: usize = 512;

fn alternate(
    t: &Timing,
    options: &[Vec<Operation>],
    ops: &mut Vec<Operation>,
) -> Result<Route, CncError> {
    let mut best = route::schedule(t, ops)?;
    for _ in 0..3 {
        let mut trial = ops.clone();
        select(t, options, &best.order, &mut trial);
        if trial == *ops {
            break;
        }
        let fixed = route::score(t, &trial, best.order.clone(), false)?;
        let optimized = route::schedule(t, &trial)?;
        let candidate =
            if fixed.total_seconds < optimized.total_seconds { fixed } else { optimized };
        if candidate.total_seconds >= best.total_seconds {
            break;
        }
        best = candidate;
        *ops = trial;
    }
    Ok(best)
}

/// Optimize travel, entry points and tool assignments on an already cleared sheet.
/// Use up to eight distributed start vertices and eight tools per contour.
/// The planner reduces entry samples to fit two million choices per sheet.
/// Alternate exact fixed-order tool selection with bounded reordering. A
/// merge requires an explicit common ID and identical approved tooling.
///
/// # Errors
/// Rejects cyclic prerequisites, inconsistent shared cuts, invalid paths,
/// invalid calibration, more than 250,000 inputs or 4,000,000 total vertices.
pub fn plan_contours(
    machine: &Machine,
    contours: &[Contour],
    profile: MotionProfile,
) -> Result<ContourPlan, CncError> {
    let timing = Timing::new(machine, profile)?;
    check_budget(
        contours.len(),
        || contours.iter().map(|c| c.points.len()).sum(),
        "contour budget",
    )?;
    check_dependencies(contours.iter().map(|c| c.after.len()).sum())?;
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut index = Vec::new();
    let mut common = BTreeMap::new();
    let mut saved_distance = 0.;
    for (i, c) in contours.iter().enumerate() {
        let bad = |reason| CncError::InvalidOperation { index: i, reason };
        if c.points.len() < if c.closed { 3 } else { 2 }
            || c.points.windows(2).any(|p| p[0] == p[1])
            || c.closed && c.points.first() == c.points.last()
        {
            return Err(bad("contour vertices"));
        }
        if c.tools.is_empty()
            || c.tools.len() > 8
            || c.tools.iter().any(|&t| t >= machine.tools.len())
        {
            return Err(bad("approved tools"));
        }
        if c.after.len() > contours.len() || c.after.iter().any(|&j| j >= contours.len() || j == i)
        {
            return Err(bad("contour prerequisite"));
        }
        if let Some(key) = &c.common_line {
            if key.is_empty() || c.points.len() != 2 || !c.reversible {
                return Err(bad("shared line requires reversible segment"));
            }
            if let Some(&id) = common.get(key) {
                let group: &mut Vec<usize> = &mut groups[id];
                let a = &contours[group[0]];
                if group.len() != 1
                    || a.tools != c.tools
                    || (a.points != c.points && !a.points.iter().rev().eq(&c.points))
                {
                    return Err(bad("incompatible common line"));
                }
                if c.after.contains(&group[0]) || a.after.contains(&i) {
                    return Err(bad("common line cannot be its own prerequisite"));
                }
                saved_distance += distance(c.points[0], c.points[1]);
                group.push(i);
                index.push(id);
                continue;
            }
            common.insert(key, groups.len());
        }
        index.push(groups.len());
        groups.push(vec![i]);
    }
    let options: Vec<_> = groups.iter().map(|g| choices(&contours[g[0]], groups.len())).collect();
    let mut ops: Vec<_> = groups
        .iter()
        .enumerate()
        .map(|(id, g)| {
            let mut after: Vec<_> =
                g.iter().flat_map(|&i| &contours[i].after).map(|&i| index[i]).collect();
            after.sort_unstable();
            after.dedup();
            Operation { after, ..options[id][0].clone() }
        })
        .collect();
    validate_operations(machine, &ops)?;
    let best = optimize(&timing, &options, &mut ops)?;
    let paths = groups
        .into_iter()
        .zip(ops)
        .map(|(sources, operation)| {
            let c = &contours[sources[0]];
            let mut points = c.points.clone();
            if c.closed {
                let i = points.iter().position(|p| *p == operation.start).expect("entry vertex");
                points.rotate_left(i);
                points.push(operation.start);
            } else if operation.start != points[0] {
                points.reverse();
            }
            PlannedPath { sources, points, operation }
        })
        .collect();
    Ok(ContourPlan { paths, route: best, saved_distance })
}

#[test]
fn dense_octagons_retain_all_tools_with_bounded_entry_sampling() {
    let c = Contour {
        points: vec![[1, 0], [2, 0], [3, 1], [3, 2], [2, 3], [1, 3], [0, 2], [0, 1]],
        closed: true,
        tools: (0..8).collect(),
        ..Default::default()
    };
    assert_eq!(choices(&c, 1).len(), 64);
    for paths in [31_251, 50_000, 100_000, MAX_OPERATIONS] {
        let options = choices(&c, paths);
        assert!(options.len() * paths <= MAX_CHOICES);
        assert!(c.tools.iter().all(|&tool| options.iter().any(|o| o.tool == tool)));
    }
}
