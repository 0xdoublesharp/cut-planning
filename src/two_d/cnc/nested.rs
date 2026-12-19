use super::*;
use crate::irregular::{
    Contour2D, IrregularLayout, IrregularPlacement, IrregularProblem, IrregularSolution,
    validate_irregular,
};
use std::collections::VecDeque;

/// Path provenance for one validated irregular sheet.
#[derive(Debug, Clone, Serialize)]
pub struct NestedSheet {
    /// Contour choices and execution order.
    pub plan: ContourPlan,
    /// Source placement for each path. There are no automatic common cuts.
    pub placement_indices: Vec<usize>,
}

fn project(
    contour: &Contour2D,
    p: &IrregularPlacement,
    scale: u32,
) -> Result<Vec<[u32; 2]>, CncError> {
    let Contour2D::Polygon { vertices } = contour else {
        return Err(CncError::InvalidParameter("polygon paths required"));
    };
    let grid = |v: f64| {
        let x = v * f64::from(scale);
        if (x.round() - x).abs() <= 1e-6 && (0.0..=f64::from(u32::MAX)).contains(&x.round()) {
            Ok(x.round() as u32)
        } else {
            Err(CncError::InvalidParameter("vertex outside machining grid"))
        }
    };
    // Match the packing transform exactly. A tiny trig residual at a distant
    // local origin becomes visible when coordinates are scaled to the grid.
    let (sin, cos) = match p.rotation_degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        _ => p.rotation_degrees.to_radians().sin_cos(),
    };
    let mut out = Vec::with_capacity(vertices.len());
    for point in vertices {
        let x = if p.mirrored { -point.x } else { point.x };
        out.push([grid(x * cos - point.y * sin + p.x)?, grid(x * sin + point.y * cos + p.y)?]);
    }
    // Only an explicit closing vertex may be dropped. Two distinct source
    // points that collapse on this grid must fail contour validation.
    if vertices.first() == vertices.last() {
        out.pop();
    }
    if out.len() < 3 || out.first() == out.last() {
        return Err(CncError::InvalidParameter("polygon path budget or degenerate ring"));
    }
    Ok(out)
}

// Exact even-odd test on grid coordinates, including boundary contact.
fn inside(p: [u32; 2], ring: &[[u32; 2]]) -> bool {
    let [x, y] = p.map(i128::from);
    let mut odd = false;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let [ax, ay] = a.map(i128::from);
        let [bx, by] = b.map(i128::from);
        let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
        if cross == 0
            && (ax.min(bx)..=ax.max(bx)).contains(&x)
            && (ay.min(by)..=ay.max(by)).contains(&y)
        {
            return true;
        }
        if (ay > y) != (by > y) && (cross > 0) == (by > ay) {
            odd = !odd;
        }
    }
    odd
}

/// Convert a complete polygon nest to sheet paths. Rates and clearance use
/// scaled grid units. Each pocket waits for the parts nested inside it.
/// Supply approved tools by demand row. No cutter offsets are inferred.
///
/// # Errors
/// Rejects invalid nesting, curved or off-grid geometry, incomplete orders,
/// insufficient declared item spacing and invalid contour or timing data.
pub fn plan_irregular(
    problem: &IrregularProblem,
    solution: &IrregularSolution,
    machine: &Machine,
    tools: &[Vec<usize>],
    scale: u32,
    mut profile: MotionProfile,
) -> Result<Vec<NestedSheet>, CncError> {
    validate_request(problem, solution, machine, tools, scale, profile)?;
    solution
        .layouts
        .iter()
        .map(|layout| plan_sheet(problem, layout, machine, tools, &scale, &mut profile))
        .collect()
}

fn validate_request(
    problem: &IrregularProblem,
    solution: &IrregularSolution,
    machine: &Machine,
    tools: &[Vec<usize>],
    scale: u32,
    profile: MotionProfile,
) -> Result<(), CncError> {
    validate_irregular(problem, solution)?;
    Timing::new(machine, profile)?;
    if scale == 0
        || tools.len() != problem.demands.len()
        || solution.unplaced_quantities.iter().any(|&n| n != 0)
    {
        return Err(CncError::InvalidParameter(
            "complete nest, positive scale and tooling per demand required",
        ));
    }
    let spacing = solution.options.item_spacing * f64::from(scale);
    let mut counts = Vec::with_capacity(tools.len());
    for (row, approved) in problem.demands.iter().zip(tools) {
        if approved.is_empty()
            || approved.len() > 8
            || approved.iter().any(|&t| {
                machine.tools.get(t).is_none_or(|tool| f64::from(tool.clearance) > spacing)
            })
        {
            return Err(CncError::InvalidParameter(
                "tool clearance exceeds nest spacing or invalid tool",
            ));
        }
        let (mut paths, mut points) = (0usize, 0usize);
        for component in &row.shape.components {
            for ring in component.holes.iter().chain([&component.exterior]) {
                let Contour2D::Polygon { vertices } = ring else {
                    return Err(CncError::InvalidParameter("polygon paths required"));
                };
                paths += 1;
                points +=
                    vertices.len().saturating_sub(usize::from(vertices.first() == vertices.last()));
            }
        }
        counts.push((paths, points));
    }
    // Reject oversized sheets before allocating their projected geometry.
    for layout in &solution.layouts {
        let (mut paths, mut points) = (0usize, 0usize);
        for placement in &layout.placements {
            let (n, v) = counts[placement.demand_index];
            paths = paths.saturating_add(n);
            points = points.saturating_add(v);
        }
        contours::check_budget(paths, || points, "polygon path budget or degenerate ring")?;
    }
    Ok(())
}

type SheetPlanner<T, S> = fn(
    &IrregularProblem,
    &IrregularLayout,
    &Machine,
    &[Vec<usize>],
    &T,
    &mut MotionProfile,
) -> Result<S, CncError>;

struct PendingNest<T, S> {
    problem: IrregularProblem,
    patterns: VecDeque<(IrregularLayout, usize)>,
    machine: Machine,
    tools: Vec<Vec<usize>>,
    options: T,
    profile: MotionProfile,
    plan: SheetPlanner<T, S>,
}

/// Pull one sheet at a time in validated layout order. The planner options
/// and sheet type default to the integer polygon API in [start_irregular].
pub struct IrregularSession<T = u32, S = NestedSheet> {
    pending: Option<PendingNest<T, S>>,
    delivered: usize,
    cancelled: bool,
}

/// Validate the complete nest and tooling once, then schedule sheets on demand.
/// Consecutive identical sheets share a layout until its last use. The session
/// keeps the mounted tool between sheets and never retains earlier output paths.
///
/// # Errors
/// Rejects invalid or incomplete nests, nonpolygon geometry, excessive path
/// or vertex counts, invalid tooling, nonpositive scale or invalid timing.
/// Each pull checks grid coordinates and machining dependencies for that sheet.
pub fn start_irregular(
    problem: IrregularProblem,
    solution: IrregularSolution,
    machine: Machine,
    tools: Vec<Vec<usize>>,
    scale: u32,
    profile: MotionProfile,
) -> Result<IrregularSession, CncError> {
    validate_request(&problem, &solution, &machine, &tools, scale, profile)?;
    Ok(IrregularSession::new(problem, solution, machine, tools, scale, profile, plan_sheet))
}

impl<T, S> IrregularSession<T, S> {
    // Call only after validating the full nest, tooling and options.
    pub(super) fn new(
        problem: IrregularProblem,
        solution: IrregularSolution,
        machine: Machine,
        tools: Vec<Vec<usize>>,
        options: T,
        profile: MotionProfile,
        plan: SheetPlanner<T, S>,
    ) -> Self {
        let mut patterns = VecDeque::<(IrregularLayout, usize)>::new();
        for layout in solution.layouts {
            if let Some((previous, count)) = patterns.back_mut()
                && *previous == layout
            {
                *count += 1;
            } else {
                patterns.push_back((layout, 1));
            }
        }
        let pending = PendingNest { problem, patterns, machine, tools, options, profile, plan };
        let pending = (!pending.patterns.is_empty()).then_some(pending);
        Self { pending, delivered: 0, cancelled: false }
    }

    /// Number of complete sheets delivered so far.
    pub fn delivered(&self) -> usize {
        self.delivered
    }

    /// Schedule the next sheet. Only `Ok(None)` confirms the job completed.
    ///
    /// # Errors
    /// A planning error stops the session and releases the remaining job.
    /// Subsequent pulls after an error or cancellation return [CncError::Cancelled].
    pub fn next_sheet(&mut self) -> Result<Option<S>, CncError> {
        if self.cancelled {
            return Err(CncError::Cancelled);
        }
        let Some(job) = self.pending.as_mut() else { return Ok(None) };
        let Some((layout, count)) = job.patterns.front_mut() else {
            self.pending = None;
            return Ok(None);
        };
        let sheet = match (job.plan)(
            &job.problem,
            layout,
            &job.machine,
            &job.tools,
            &job.options,
            &mut job.profile,
        ) {
            Ok(sheet) => sheet,
            Err(error) => {
                self.cancel();
                return Err(match error {
                    CncError::Geometry(reason) => {
                        CncError::Geometry(format!("sheet {}, {reason}", self.delivered))
                    }
                    other => other,
                });
            }
        };
        self.delivered += 1;
        *count -= 1;
        if *count == 0 {
            job.patterns.pop_front();
        }
        if job.patterns.is_empty() {
            self.pending = None;
        }
        Ok(Some(sheet))
    }

    /// Stop delivery and release all pending layouts and shared inputs.
    pub fn cancel(&mut self) {
        if self.pending.take().is_some() {
            self.cancelled = true;
        }
    }
}

fn plan_sheet(
    problem: &IrregularProblem,
    layout: &IrregularLayout,
    machine: &Machine,
    tools: &[Vec<usize>],
    &scale: &u32,
    profile: &mut MotionProfile,
) -> Result<NestedSheet, CncError> {
    let mut paths = Vec::new();
    let mut placement_indices = Vec::new();
    let mut component_ids = Vec::new();
    let mut holes = Vec::new();
    let mut exteriors = Vec::new();
    let mut next_component = 0usize;
    for (i, p) in layout.placements.iter().enumerate() {
        let row = p.demand_index;
        for component in &problem.demands[row].shape.components {
            let comp = next_component;
            next_component += 1;
            let start = paths.len();
            for ring in component.holes.iter().chain([&component.exterior]) {
                let points = project(ring, p, scale)?;
                let id = paths.len();
                let mut path = Contour {
                    points,
                    closed: true,
                    tools: tools[row].clone(),
                    ..Default::default()
                };
                if id == start + component.holes.len() {
                    path.after.extend(start..id);
                    exteriors.push(rstar::primitives::GeomWithData::new(
                        [i64::from(path.points[0][0]), i64::from(path.points[0][1])],
                        id,
                    ));
                } else {
                    holes.push(id);
                }
                paths.push(path);
                placement_indices.push(i);
                component_ids.push(comp);
            }
        }
    }
    // Only exterior witnesses in the pocket bounding box can be inside.
    let index = rstar::RTree::bulk_load(exteriors);
    let mut edges: usize = paths.iter().map(|p| p.after.len()).sum();
    for hole in holes {
        let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
        for point in &paths[hole].points {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
        let bounds = rstar::AABB::from_corners(
            [i64::from(lo[0]), i64::from(lo[1])],
            [i64::from(hi[0]), i64::from(hi[1])],
        );
        let mut candidates: Vec<usize> = index
            .locate_in_envelope_intersecting(bounds)
            .map(|entry| entry.data)
            .filter(|&outer| component_ids[outer] != component_ids[hole])
            .collect();
        candidates.sort_unstable();
        for outer in candidates {
            if inside(paths[outer].points[0], &paths[hole].points) {
                edges += 1;
                check_dependencies(edges)?;
                paths[hole].after.push(outer);
            }
        }
    }
    let plan = plan_contours(machine, &paths, *profile)?;
    profile.mounted_tool =
        plan.route.order.last().map(|&i| plan.paths[i].operation.tool).or(profile.mounted_tool);
    Ok(NestedSheet { plan, placement_indices })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::irregular::{Point2D, solve_irregular};

    fn two_sheets() -> (IrregularProblem, IrregularSolution, Machine) {
        let panel = |w| {
            serde_json::json!({"components":[{"exterior":{
                "kind":"polygon", "vertices":[{"x":0,"y":0},{"x":w,"y":0},{"x":w,"y":2},{"x":0,"y":2}]
            }}]})
        };
        let problem: IrregularProblem = serde_json::from_value(serde_json::json!({
            "bins":[{"name":"sheet","shape":panel(3),"quantity":2}],
            "demands":[{"name":"panel","shape":panel(2),"quantity":2}]
        }))
        .expect("problem");
        let solution = solve_irregular(problem.clone(), Default::default()).expect("nest");
        assert_eq!(solution.layouts.len(), 2);
        let machine = Machine {
            tools: vec![Tool { feed_per_minute: 60., clearance: 0 }; 2],
            rapid_per_minute: 60.,
            change_seconds: 10.,
            engage_seconds: 1.,
        };
        (problem, solution, machine)
    }

    #[test]
    fn streamed_sheets_match_collector_and_carry_the_mounted_tool() {
        let (problem, mut solution, machine) = two_sheets();
        solution.layouts[1] = solution.layouts[0].clone();
        let profile =
            MotionProfile { mounted_tool: Some(0), load_seconds: 4., ..Default::default() };
        let tools = vec![vec![1]];
        let collected =
            plan_irregular(&problem, &solution, &machine, &tools, 1, profile).expect("collected");
        let mut session =
            start_irregular(problem, solution, machine, tools, 1, profile).expect("stream");
        assert_eq!(session.pending.as_ref().expect("pending").patterns.len(), 1);
        assert_eq!(session.delivered(), 0);
        for (i, expected) in collected.iter().enumerate() {
            let sheet = session.next_sheet().expect("pull").expect("sheet");
            assert_eq!(session.delivered(), i + 1);
            assert_eq!(sheet.plan.route.tool_changes, usize::from(i == 0));
            assert_eq!(
                serde_json::to_value(sheet).expect("sheet"),
                serde_json::to_value(expected).expect("collected")
            );
        }
        assert!(session.pending.is_none());
        session.cancel();
        for _ in 0..2 {
            assert!(session.next_sheet().expect("finished").is_none());
        }
    }

    #[test]
    fn cancellation_and_late_grid_error_release_the_unfinished_job() {
        let (problem, mut solution, machine) = two_sheets();
        solution.layouts[1].placements[0].x = 0.5;
        solution.layouts[1].used_width = 2.5;
        for cancel in [true, false] {
            let mut session = start_irregular(
                problem.clone(),
                solution.clone(),
                machine.clone(),
                vec![vec![0]],
                1,
                Default::default(),
            )
            .expect("valid geometry");
            assert!(session.next_sheet().expect("first sheet").is_some());
            if cancel {
                session.cancel();
                session.cancel();
            } else {
                assert!(matches!(
                    session.next_sheet(),
                    Err(CncError::InvalidParameter("vertex outside machining grid"))
                ));
            }
            assert!(session.pending.is_none());
            assert_eq!(session.delivered(), 1);
            assert!(matches!(session.next_sheet(), Err(CncError::Cancelled)));
        }
    }

    #[test]
    fn stream_rejects_bad_tools_and_inconsistent_nests_before_delivery() {
        let (problem, mut solution, machine) = two_sheets();
        let start = |solution, tool| {
            start_irregular(
                problem.clone(),
                solution,
                machine.clone(),
                vec![vec![tool]],
                1,
                Default::default(),
            )
        };
        assert!(matches!(start(solution.clone(), 2), Err(CncError::InvalidParameter(_))));
        solution.layouts[1].placements[0].x = 100.;
        assert!(matches!(start(solution, 0), Err(CncError::Packing(_))));
    }

    #[test]
    fn grid_membership_matches_a_concave_pocket_in_both_directions() {
        let mut ring = [[1, 1], [6, 1], [6, 3], [3, 3], [3, 6], [1, 6]];
        for _ in 0..2 {
            for x in 0..=7 {
                for y in 0..=7 {
                    let expected =
                        (1..=6).contains(&x) && (1..=6).contains(&y) && (x <= 3 || y <= 3);
                    assert_eq!(inside([x, y], &ring), expected, "{x}, {y}");
                }
            }
            ring.reverse();
        }
    }

    #[test]
    fn pocket_bounds_are_only_a_prefilter_for_release_order() {
        let (mut problem, solution, machine) = two_sheets();
        let ring = |points: &[(f64, f64)]| Contour2D::Polygon {
            vertices: points.iter().map(|&(x, y)| Point2D { x, y }).collect(),
        };
        let mut insert = problem.demands[0].clone();
        insert.shape.components[0].exterior = ring(&[(0., 0.), (1., 0.), (1., 1.), (0., 1.)]);
        problem.demands.push(insert);
        let frame = &mut problem.demands[0].shape.components[0];
        frame.exterior = ring(&[(8., 8.), (6., 10.), (0., 10.), (0., 0.), (10., 0.), (10., 6.)]);
        frame.holes.push(ring(&[(2., 2.), (8., 2.), (2., 8.)]));
        let mut layout = solution.layouts[0].clone();
        let original = layout.placements[0].clone();
        // Inside the triangle, above the frame, and beyond its clipped corner.
        for (x, y) in [(3., 3.), (4., 12.), (8., 8.)] {
            layout.placements.push(IrregularPlacement {
                demand_index: 1,
                x,
                y,
                ..original.clone()
            });
        }
        let sheet = plan_sheet(
            &problem,
            &layout,
            &machine,
            &[vec![0], vec![0]],
            &1,
            &mut Default::default(),
        )
        .expect("route");
        assert_eq!(sheet.plan.paths[0].operation.after, [2]);
        assert_eq!(sheet.plan.paths[1].operation.after, [0]);
    }

    #[test]
    fn projected_paths_reject_curves_grid_overflow_and_fractional_vertices() {
        let point = Point2D { x: 1., y: 2. };
        let ring = Contour2D::Polygon {
            vertices: vec![point, Point2D { x: 2., y: 2. }, Point2D { x: 1., y: 4. }, point],
        };
        let mut p = IrregularPlacement {
            demand_index: 0,
            x: 10.,
            y: 10.,
            mirrored: true,
            rotation_degrees: 90.,
        };
        assert_eq!(project(&ring, &p, 1).expect("quarter turn"), [[8, 9], [8, 8], [6, 9]]);
        p.rotation_degrees = 180.;
        assert_eq!(project(&ring, &p, 1).expect("half turn"), [[11, 8], [12, 8], [11, 6]]);
        assert!(project(&Contour2D::Circle { center: point, radius: 1. }, &p, 1).is_err());
        assert!(project(&ring, &p, u32::MAX).is_err());
        let thin = Contour2D::Polygon {
            vertices: vec![point, Point2D { x: 5., y: 2. }, Point2D { x: 1., y: 2.000_000_1 }],
        };
        assert!(project(&thin, &p, 1).is_err());
        let short = Contour2D::Polygon { vertices: vec![point, Point2D { x: 5., y: 2. }, point] };
        assert!(project(&short, &p, 1).is_err());
        p.rotation_degrees = 45.;
        assert!(project(&ring, &p, 1).is_err());
    }
}
