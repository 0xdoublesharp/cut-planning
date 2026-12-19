//! Segment-preserving routing of validated irregular nests.
//!
//! The source describes approved paths. Cutter offsets are never inferred.
//! Paths retain the source entry and direction, including across reflections.

use super::*;
use crate::irregular::{
    Contour2D, CurveSegment2D as Segment, IrregularLayout, IrregularOptions, IrregularPlacement,
    IrregularProblem, IrregularSolution, Point2D as Point, validate_irregular,
};
use std::f64::consts::{FRAC_PI_2, TAU};

mod checks;
#[cfg(test)]
mod tests;

/// Length unit for a source nest or an output coordinate system.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    /// Millimeters.
    #[default]
    Mm,
    /// International inches (25.4 millimeters).
    Inch,
}

/// Geometry conversion for [plan_irregular_precise]. Machine feeds, tool
/// clearances and acceleration are specified in the **output** length unit.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrecisionOptions {
    /// Length unit of the original irregular problem. Defaults to millimeters.
    pub source_unit: LengthUnit,
    /// Length unit of returned points and distances. Defaults to millimeters.
    pub output_unit: LengthUnit,
    /// Home location in original sheet coordinates, before unit conversion.
    pub origin: [f64; 2],
    /// Flip the Y axis around home and reverse arc handedness.
    pub y_down: bool,
    /// Optional positive grid step in output units. Rounding requires linearization.
    pub resolution: Option<f64>,
    /// Maximum combined chord and rounding error in output units.
    pub max_deviation: f64,
    /// Explicitly replace arcs with line segments under the error budget.
    pub linearize: bool,
    /// Optional fractional minima in output units, one per machine tool.
    /// The required gap is the larger of this value and Tool::clearance.
    pub tool_clearances: Option<Vec<f64>>,
}

/// One closed path. A full circle is an arc returning to its start.
/// Segment indices in the output map back to the original source ring.
#[derive(Debug, Clone, Serialize)]
pub struct PrecisionPath {
    /// Index into the corresponding layout.
    pub placement_index: usize,
    /// Component in the original demand shape.
    pub component_index: usize,
    /// Original hole index, or None for the exterior.
    pub hole_index: Option<usize>,
    /// Signed entry and exit in output units.
    pub start: Point,
    /// Ordered path with the closing segment explicit.
    pub segments: Vec<Segment>,
    /// Original segment per output segment. Circles have one source segment.
    pub source_segments: Vec<usize>,
    /// Selected machine tool.
    pub tool: usize,
    /// Paths on this sheet that must finish first.
    pub after: Vec<usize>,
    /// Length of the returned path at cutting feed.
    pub distance: f64,
}

/// Routed paths in the corresponding irregular layout's coordinates.
#[derive(Debug, Clone, Serialize)]
pub struct PrecisionSheet {
    /// Paths in placement, component and hole-before-outline order.
    pub paths: Vec<PrecisionPath>,
    /// Schedule with indices into [Self::paths].
    pub route: Route,
}

fn length(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn end(segment: &Segment) -> Point {
    match *segment {
        Segment::Line { end } | Segment::Arc { end, .. } => end,
    }
}

fn sweep(a: Point, b: Point, center: Point, clockwise: bool) -> f64 {
    let angle = |p: Point| (p.y - center.y).atan2(p.x - center.x);
    let sign = if clockwise { -1. } else { 1. };
    sign * if a == b { TAU } else { (sign * (angle(b) - angle(a))).rem_euclid(TAU) }
}

impl PrecisionOptions {
    fn convert(&self, value: f64) -> f64 {
        match (self.source_unit, self.output_unit) {
            (LengthUnit::Mm, LengthUnit::Inch) => value / 25.4,
            (LengthUnit::Inch, LengthUnit::Mm) => value * 25.4,
            _ => value,
        }
    }

    fn rounding_budget(&self) -> f64 {
        // Include roundoff in the decimal grid product. Reserve the same
        // amount here and in the subdivision calculation.
        self.resolution.unwrap_or_default() * (std::f64::consts::FRAC_1_SQRT_2 + 1e-12)
    }

    fn chord_budget(&self) -> f64 {
        self.max_deviation - self.rounding_budget()
    }

    fn validate(&self) -> Result<(), CncError> {
        if !self.origin.iter().all(|v| v.is_finite())
            || !self.max_deviation.is_finite()
            || self.max_deviation < 0.
            || self.resolution.is_some_and(|r| !r.is_finite() || r <= 0.)
            || (self.linearize && self.chord_budget() <= 0.)
        {
            return Err(CncError::InvalidParameter("precision options or exhausted chord budget"));
        }
        Ok(())
    }

    fn snap(&self, p: Point) -> Result<Point, CncError> {
        let Some(step) = self.resolution else { return Ok(p) };
        let round = |v: f64| (v / step).round() * step;
        let q = Point { x: round(p.x), y: round(p.y) };
        let error = length(p, q);
        let on_grid = |v: f64, rounded: f64, origin: f64| {
            // Subtraction near home can erase significant digits. Bound the
            // allowance per axis and never accept a sizable fraction of a cell.
            let scale = v.abs().max(self.convert(origin.abs())).max(step * 8.);
            (v - rounded).abs() <= (4. * f64::EPSILON * scale).min(step * 1e-7)
        };
        if !error.is_finite()
            || error > self.rounding_budget()
            || (!self.linearize
                && (!on_grid(p.x, q.x, self.origin[0]) || !on_grid(p.y, q.y, self.origin[1])))
        {
            return Err(CncError::Geometry(format!("off-grid point, rounding error {error}")));
        }
        Ok(if self.linearize { q } else { p })
    }

    fn transform(
        &self,
        p: Option<&IrregularPlacement>,
    ) -> impl Fn(Point) -> Result<Point, CncError> {
        let angle = p.map_or(0., |p| p.rotation_degrees.rem_euclid(360.));
        let (sin, cos) = match angle {
            0. => (0., 1.),
            90. => (1., 0.),
            180. => (0., -1.),
            270. => (-1., 0.),
            _ => angle.to_radians().sin_cos(),
        };
        move |point| {
            let x = if p.is_some_and(|p| p.mirrored) { -point.x } else { point.x };
            let tx = p.map_or(0., |p| p.x) - self.origin[0];
            let ty = p.map_or(0., |p| p.y) - self.origin[1];
            let x_out = self.convert(x * cos - point.y * sin + tx);
            let y_out = self.convert(x * sin + point.y * cos + ty);
            if !x_out.is_finite() || !y_out.is_finite() {
                return Err(CncError::InvalidParameter("coordinate overflow"));
            }
            Ok(Point { x: x_out, y: if self.y_down { -y_out } else { y_out } })
        }
    }
}

fn project(
    source: &Contour2D,
    placement: Option<&IrregularPlacement>,
    options: &PrecisionOptions,
    budget: &mut usize,
) -> Result<PrecisionPath, CncError> {
    project_ring::<true>(source, placement, options, budget)
}

// Count subdivisions with the same transformed radii and error budget used
// for delivery. The counting pass never allocates or traverses the chords.
fn project_ring<const EMIT: bool>(
    source: &Contour2D,
    placement: Option<&IrregularPlacement>,
    options: &PrecisionOptions,
    budget: &mut usize,
) -> Result<PrecisionPath, CncError> {
    let transform = options.transform(placement);
    let flipped = placement.is_some_and(|p| p.mirrored) ^ options.y_down;
    let first = match source {
        Contour2D::Polygon { vertices } => vertices[0],
        Contour2D::Curve { start, .. } => *start,
        Contour2D::Circle { center, radius } => Point { x: center.x + radius, y: center.y },
    };
    let mut previous = first;
    let mut from = transform(first)?;
    let start = if EMIT { options.snap(from)? } else { from };
    let mut path = PrecisionPath {
        placement_index: 0,
        component_index: 0,
        hole_index: None,
        start,
        segments: vec![],
        source_segments: vec![],
        tool: 0,
        after: vec![],
        distance: 0.,
    };
    let mut last = start;
    let mut area = 0.;
    let mut emitted_area = 0.;
    let cross =
        |a: Point, b: Point| (a.x - start.x) * (b.y - start.y) - (b.x - start.x) * (a.y - start.y);
    let mut append = |i: usize, s: Segment| -> Result<(), CncError> {
        let to = transform(end(&s))?;
        // A distant home can consume the mantissa of an otherwise valid
        // local feature. In particular, merged arc ends mean a full circle.
        let expected = options.convert(length(previous, end(&s)));
        let lost = (length(from, to) - expected).abs();
        let tolerance = 1e-9 * expected.max(options.convert(1.));
        if (previous != end(&s) && from == to)
            || lost.partial_cmp(&tolerance).is_none_or(std::cmp::Ordering::is_gt)
        {
            return Err(CncError::Geometry(format!("segment {i} lost precision by {lost}")));
        }
        let source_start = previous;
        previous = end(&s);
        let mut pieces = 1;
        let mut arc = None;
        area += cross(from, to);
        if let Segment::Arc { center, clockwise, .. } = s {
            let expected_radius = options.convert(match source {
                Contour2D::Circle { radius, .. } => *radius,
                _ => length(source_start, center),
            });
            let center = transform(center)?;
            let clockwise = clockwise ^ flipped;
            let radius = length(from, center);
            let delta = sweep(from, to, center, clockwise);
            let mismatch =
                (radius - length(to, center)).abs().max((radius - expected_radius).abs());
            if !radius.is_finite()
                || radius == 0.
                || delta == 0.
                || mismatch
                    .partial_cmp(&(1e-9 * radius.max(options.convert(1.))))
                    .is_none_or(std::cmp::Ordering::is_gt)
            {
                return Err(CncError::Geometry(format!(
                    "invalid arc {i}, radius mismatch {mismatch}"
                )));
            }
            area += radius * radius * (delta - delta.sin());
            if !options.linearize {
                options.snap(center)?;
                options.snap(to)?;
                *budget =
                    budget.checked_sub(1).ok_or(CncError::InvalidParameter("segment budget"))?;
                path.segments.push(Segment::Arc { end: to, center, clockwise });
                path.source_segments.push(i);
                path.distance += radius * delta.abs();
                last = to;
                from = to;
                return Ok(());
            }
            // r * (1 - cos(step/2)) = 2r * sin(step/4)^2. Reserve
            // endpoint mismatch and worst-case grid rounding before subdivision.
            let tol = options.chord_budget() - mismatch;
            if tol <= 0. {
                return Err(CncError::Geometry(format!(
                    "arc {i} radius mismatch {mismatch} exceeds tolerance"
                )));
            }
            let step = (4. * (tol / (2. * radius)).min(1.).sqrt().asin()).min(FRAC_PI_2);
            pieces = ((delta.abs() / step).ceil() as usize).max(1);
            arc = Some((center, radius, (from.y - center.y).atan2(from.x - center.x), delta));
        }
        *budget = budget.checked_sub(pieces).ok_or(CncError::InvalidParameter("segment budget"))?;
        if !EMIT {
            from = to;
            return Ok(());
        }
        for j in 1..=pieces {
            let next = if j < pieces
                && let Some((c, r, a, d)) = arc
            {
                let (sin, cos) = (a + d * (j as f64 / pieces as f64)).sin_cos();
                Point { x: c.x + r * cos, y: c.y + r * sin }
            } else {
                to
            };
            let next = options.snap(next)?;
            if last == next {
                return Err(CncError::Geometry(format!("collapsed segment {i}")));
            }
            path.segments.push(Segment::Line { end: next });
            path.source_segments.push(i);
            path.distance += length(last, next);
            emitted_area += cross(last, next);
            last = next;
        }
        from = to;
        Ok(())
    };
    match source {
        Contour2D::Polygon { vertices } => {
            let n = vertices.len() - usize::from(vertices.last() == Some(&first));
            for i in 0..n {
                append(i, Segment::Line { end: vertices[(i + 1) % n] })?;
            }
        }
        Contour2D::Circle { center, .. } => {
            append(0, Segment::Arc { end: first, center: *center, clockwise: false })?
        }
        Contour2D::Curve { segments, .. } => {
            for (i, s) in segments.iter().enumerate() {
                append(i, s.clone())?;
            }
        }
    }
    if !EMIT {
        return Ok(path);
    }
    if last != start
        || !path.distance.is_finite()
        || !area.is_finite()
        || area == 0.
        || (options.linearize && (emitted_area == 0. || area.signum() != emitted_area.signum()))
    {
        return Err(CncError::Geometry("open, collapsed or inverted ring".into()));
    }
    Ok(path)
}

// The spatial index uses axis ranks. Distances always use the signed,
// unrounded coordinate table, even for moves from home.
fn schedule(
    paths: &mut [PrecisionPath],
    layout: &IrregularLayout,
    machine: &Machine,
    tools: &[Vec<usize>],
    profile: MotionProfile,
) -> Result<Route, CncError> {
    let mut axes = [vec![0.], vec![0.]];
    for path in paths.iter() {
        axes[0].push(path.start.x);
        axes[1].push(path.start.y);
    }
    for axis in &mut axes {
        axis.sort_unstable_by(f64::total_cmp);
        axis.dedup();
    }
    let mut timing = Timing::new(machine, profile)?;
    timing.axes = Some(&axes);
    let has_tool_choice = paths
        .iter()
        .any(|path| tools[layout.placements[path.placement_index].demand_index].len() > 1);
    let mut ops = Vec::with_capacity(paths.len());
    for path in paths.iter() {
        let start = [
            axes[0].partition_point(|&x| x < path.start.x) as u32,
            axes[1].partition_point(|&y| y < path.start.y) as u32,
        ];
        let tool = tools[layout.placements[path.placement_index].demand_index][0];
        ops.push(Operation {
            tool,
            start,
            end: start,
            distance: path.distance,
            after: path.after.clone(),
        });
    }
    validate_operations(machine, &ops)?;
    let mut best = route::schedule(&timing, &ops)?;
    if has_tool_choice {
        let choices: Vec<Vec<Operation>> = paths
            .iter()
            .zip(&ops)
            .map(|(path, op)| {
                tools[layout.placements[path.placement_index].demand_index]
                    .iter()
                    .map(|&tool| Operation { tool, after: vec![], ..*op })
                    .collect()
            })
            .collect();
        let mut trial = ops.clone();
        contours::select(&timing, &choices, &best.order, &mut trial);
        if trial != ops {
            let fixed = route::score(&timing, &trial, best.order.clone(), false)?;
            let reordered = route::schedule(&timing, &trial)?;
            let candidate =
                if fixed.total_seconds < reordered.total_seconds { fixed } else { reordered };
            if candidate.total_seconds < best.total_seconds {
                best = candidate;
                ops = trial;
            }
        }
    }
    for (path, op) in paths.iter_mut().zip(ops) {
        path.tool = op.tool;
    }
    Ok(best)
}

fn plan_sheet(
    problem: &IrregularProblem,
    layout: &IrregularLayout,
    machine: &Machine,
    tools: &[Vec<usize>],
    config: &(PrecisionOptions, IrregularOptions),
    profile: &mut MotionProfile,
) -> Result<PrecisionSheet, CncError> {
    let options = &config.0;
    let mut approximated = options.resolution.is_some();
    let mut paths = Vec::new();
    let mut budget = 4_000_000;
    for (placement_index, p) in layout.placements.iter().enumerate() {
        for (component_index, component) in
            problem.demands[p.demand_index].shape.components.iter().enumerate()
        {
            let base = paths.len();
            for (ring_index, ring) in
                component.holes.iter().chain([&component.exterior]).enumerate()
            {
                if paths.len() >= MAX_OPERATIONS {
                    return Err(CncError::InvalidParameter("sheet operation budget"));
                }
                approximated |= !matches!(ring, Contour2D::Polygon { .. });
                let mut path = project(ring, Some(p), options, &mut budget).map_err(|e| match e {
                    CncError::Geometry(reason) => CncError::Geometry(format!(
                        "placement {placement_index}, component {component_index}, ring {ring_index}: {reason}"
                    )),
                    other => other,
                })?;
                path.placement_index = placement_index;
                path.component_index = component_index;
                if ring_index < component.holes.len() {
                    path.hole_index = Some(ring_index);
                } else {
                    path.after.extend(base..paths.len());
                }
                paths.push(path);
            }
        }
    }
    // Unsnapped polygons already passed validate_irregular in source units.
    // Their rigid transform preserves exact gaps that subtraction after
    // conversion to inches can understate by several ULPs.
    if options.linearize && approximated {
        checks::validate(&paths, &problem.bins[layout.bin_index], &config.1, options)?;
    }
    checks::dependencies(&mut paths)?;
    let route = schedule(&mut paths, layout, machine, tools, *profile)?;
    if let Some(&last) = route.order.last() {
        profile.mounted_tool = Some(paths[last].tool);
    }
    Ok(PrecisionSheet { paths, route })
}

fn validate_request(
    problem: &IrregularProblem,
    solution: &IrregularSolution,
    machine: &Machine,
    tools: &[Vec<usize>],
    precision: &PrecisionOptions,
    profile: MotionProfile,
) -> Result<(), CncError> {
    precision.validate()?;
    Timing::new(machine, profile)?;
    validate_irregular(problem, solution)?;
    if !solution.feasible || tools.len() != problem.demands.len() {
        return Err(CncError::InvalidParameter("complete nest and tooling per demand required"));
    }
    if precision.tool_clearances.as_ref().is_some_and(|gaps| {
        gaps.len() != machine.tools.len() || gaps.iter().any(|g| !g.is_finite() || *g < 0.)
    }) {
        return Err(CncError::InvalidParameter("one nonnegative clearance per machine tool"));
    }
    let spacing = precision.convert(solution.options.item_spacing);
    if tools.iter().any(|row| {
        row.is_empty()
            || row.len() > 8
            || row.iter().any(|&t| {
                machine.tools.get(t).is_none_or(|tool| {
                    let extra = precision.tool_clearances.as_ref().map_or(0., |gaps| gaps[t]);
                    f64::from(tool.clearance).max(extra) > spacing
                })
            })
    }) {
        return Err(CncError::InvalidParameter("invalid tool or clearance exceeds nest spacing"));
    }
    for layout in &solution.layouts {
        let mut paths = MAX_OPERATIONS;
        let mut segments = 4_000_000usize;
        for placement in &layout.placements {
            let shape = &problem.demands[placement.demand_index].shape;
            for component in &shape.components {
                for ring in component.holes.iter().chain([&component.exterior]) {
                    paths = paths
                        .checked_sub(1)
                        .ok_or(CncError::InvalidParameter("sheet operation budget"))?;
                    let count = match ring {
                        Contour2D::Polygon { vertices } => vertices
                            .len()
                            .saturating_sub(usize::from(vertices.first() == vertices.last())),
                        _ if precision.linearize => {
                            project_ring::<false>(ring, Some(placement), precision, &mut segments)?;
                            continue;
                        }
                        Contour2D::Curve { segments, .. } => segments.len(),
                        Contour2D::Circle { .. } => 1,
                    };
                    segments = segments
                        .checked_sub(count)
                        .ok_or(CncError::InvalidParameter("segment budget"))?;
                }
            }
        }
    }
    Ok(())
}

/// Pull one sheet of analytic or tolerance-controlled segments at a time.
pub type PrecisionSession = IrregularSession<(PrecisionOptions, IrregularOptions), PrecisionSheet>;

/// Validate the nest and prepare to route on demand. Identical consecutive
/// layouts share a pattern. The mounted tool is carried between sheets.
///
/// # Errors
/// Rejects incomplete nests, invalid options, calibration or tools, and sheets
/// over the path or segment limits. Each pull checks geometry and dependencies.
pub fn start_irregular_precise(
    problem: IrregularProblem,
    solution: IrregularSolution,
    machine: Machine,
    tools: Vec<Vec<usize>>,
    precision: PrecisionOptions,
    profile: MotionProfile,
) -> Result<PrecisionSession, CncError> {
    validate_request(&problem, &solution, &machine, &tools, &precision, profile)?;
    let config = (precision, solution.options.clone());
    Ok(IrregularSession::new(problem, solution, machine, tools, config, profile, plan_sheet))
}

/// Collect all sheets for a complete nest. Set `linearize` and a positive
/// deviation to request checked polyline output. Otherwise circular arcs
/// remain analytic. Feed, acceleration and clearance use output units.
/// For large jobs, use [start_irregular_precise] to bound retained outputs.
///
/// # Errors
/// Returns validation, geometry and scheduling failures for the first invalid sheet.
pub fn plan_irregular_precise(
    problem: &IrregularProblem,
    solution: &IrregularSolution,
    machine: &Machine,
    tools: &[Vec<usize>],
    precision: PrecisionOptions,
    mut profile: MotionProfile,
) -> Result<Vec<PrecisionSheet>, CncError> {
    validate_request(problem, solution, machine, tools, &precision, profile)?;
    let config = (precision, solution.options.clone());
    solution
        .layouts
        .iter()
        .enumerate()
        .map(|(index, layout)| {
            plan_sheet(problem, layout, machine, tools, &config, &mut profile).map_err(
                |e| match e {
                    CncError::Geometry(reason) => {
                        CncError::Geometry(format!("sheet {index}, {reason}"))
                    }
                    other => other,
                },
            )
        })
        .collect()
}
