use super::*;
use crate::irregular::{
    Contour2D, IrregularPlacement, IrregularProblem, IrregularSolution, validate_irregular,
};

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
    if out.first() == out.last() {
        out.pop();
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
    let mut sheets = Vec::new();
    for layout in &solution.layouts {
        let mut paths = Vec::new();
        let mut placement_indices = Vec::new();
        let mut holes = Vec::new();
        let mut exteriors = Vec::new();
        let mut vertices = 0;
        for (i, p) in layout.placements.iter().enumerate() {
            let row = p.demand_index;
            if tools[row].is_empty()
                || tools[row].len() > 8
                || tools[row].iter().any(|&t| {
                    machine.tools.get(t).is_none_or(|tool| {
                        f64::from(tool.clearance) > solution.options.item_spacing * f64::from(scale)
                    })
                })
            {
                return Err(CncError::InvalidParameter(
                    "tool clearance exceeds nest spacing or invalid tool",
                ));
            }
            for component in &problem.demands[row].shape.components {
                let start = paths.len();
                for ring in component.holes.iter().chain([&component.exterior]) {
                    let points = project(ring, p, scale)?;
                    vertices += points.len();
                    if points.len() < 3 || paths.len() >= 512 || vertices > 65536 {
                        return Err(CncError::InvalidParameter(
                            "polygon path budget or degenerate ring",
                        ));
                    }
                    let id = paths.len();
                    let mut path = Contour {
                        points,
                        closed: true,
                        tools: tools[row].clone(),
                        ..Default::default()
                    };
                    if id == start + component.holes.len() {
                        path.after.extend(start..id);
                        exteriors.push(id);
                    } else {
                        holes.push(id);
                    }
                    paths.push(path);
                    placement_indices.push(i);
                }
            }
        }
        for hole in holes {
            for &outer in &exteriors {
                if !paths[outer].after.contains(&hole)
                    && inside(paths[outer].points[0], &paths[hole].points)
                {
                    paths[hole].after.push(outer);
                }
            }
        }
        let plan = plan_contours(machine, &paths, profile)?;
        if let Some(&i) = plan.route.order.last() {
            profile.mounted_tool = Some(plan.paths[i].operation.tool);
        }
        sheets.push(NestedSheet { plan, placement_indices });
    }
    Ok(sheets)
}
