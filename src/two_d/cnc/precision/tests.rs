use super::*;
use crate::irregular::{IrregularOptions, solve_irregular};
use serde_json::json;

fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn machine() -> Machine {
    Machine {
        tools: vec![
            Tool { feed_per_minute: 60., clearance: 0 },
            Tool { feed_per_minute: 120., clearance: 0 },
        ],
        rapid_per_minute: 60.,
        change_seconds: 0.,
        engage_seconds: 0.,
    }
}

fn square(x: f64, y: f64, w: f64) -> Contour2D {
    Contour2D::Polygon {
        vertices: vec![point(x, y), point(x + w, y), point(x + w, y + w), point(x, y + w)],
    }
}

fn nest(ring: Contour2D) -> (IrregularProblem, IrregularSolution) {
    let problem:IrregularProblem=serde_json::from_value(json!({
        "bins":[{"name":"stock","shape":{"components":[{"exterior":square(0.,0.,20.)}]},"quantity":1}],
        "demands":[{"name":"part","shape":{"components":[{"exterior":ring}]},"quantity":1}]
    })).expect("fixture");
    let solution = solve_irregular(
        problem.clone(),
        IrregularOptions { bin_spacing: 1., ..Default::default() },
    )
    .expect("solve");
    assert!(solution.feasible);
    (problem, solution)
}

#[test]
fn circles_use_analytic_length_and_signed_rapid_time() {
    let (problem, sol) = nest(Contour2D::Circle { center: point(0., 0.), radius: 2.5 });
    let options = PrecisionOptions { origin: [22.5, 23.25], y_down: true, ..Default::default() };
    let m = machine();
    let run = |precision| {
        plan_irregular_precise(
            &problem,
            &sol,
            &m,
            &[vec![0, 1]],
            precision,
            MotionProfile::default(),
        )
        .expect("plan")
        .remove(0)
    };
    let sheet = run(options.clone());
    let c = &sheet.paths[0];
    assert!(c.start.x < 0. && c.start.y > 0.);
    assert_eq!(c.tool, 1);
    assert_eq!(c.source_segments, [0]);
    assert!(matches!(c.segments.as_slice(),[Segment::Arc{clockwise:true,end,..}] if *end==c.start));
    assert!((c.distance - 2.5 * TAU).abs() < 1e-10);
    assert!((sheet.route.rapid_distance - length(c.start, point(0., 0.))).abs() < 1e-12);
    assert!((sheet.route.cutting_seconds - c.distance / 2.).abs() < 1e-12);
    let inches = run(PrecisionOptions { output_unit: LengthUnit::Inch, ..options });
    assert!((sheet.route.total_seconds - inches.route.total_seconds * 25.4).abs() < 1e-10);
    assert!(plan_irregular(&problem, &sol, &m, &[vec![0]], 1, Default::default()).is_err());
}

#[test]
fn major_arc_preserves_handedness_and_endpoint_mapping() {
    let a = point(1., 0.);
    let b = point(0., -1.);
    let shape = Contour2D::Curve {
        start: a,
        segments: vec![
            Segment::Arc { center: point(0., 0.), end: b, clockwise: false },
            Segment::Line { end: a },
        ],
    };
    let placement = IrregularPlacement {
        demand_index: 0,
        x: 1.5,
        y: 2.,
        mirrored: true,
        rotation_degrees: 90.,
    };
    let run = |y_down| {
        project(
            &shape,
            Some(&placement),
            &PrecisionOptions { y_down, ..Default::default() },
            &mut 2,
        )
        .expect("major arc")
    };
    let p = run(false);
    assert_eq!(p.start, point(1.5, 1.));
    assert_eq!(
        p.segments[0],
        Segment::Arc { center: point(1.5, 2.), end: point(2.5, 2.), clockwise: true }
    );
    assert_eq!(p.source_segments, [0, 1]);
    assert!((p.distance - 3. * FRAC_PI_2 - 2f64.sqrt()).abs() < 1e-12);
    assert!(matches!(run(true).segments[0], Segment::Arc { clockwise: false, .. }));
}

#[test]
fn chord_and_rounding_errors_share_one_budget() {
    let (problem, sol) = nest(Contour2D::Circle { center: point(0., 0.), radius: 2. });
    let opts = PrecisionOptions {
        linearize: true,
        resolution: Some(0.01),
        max_deviation: 0.02,
        ..Default::default()
    };
    let plans = plan_irregular_precise(
        &problem,
        &sol,
        &machine(),
        &[vec![0]],
        opts.clone(),
        MotionProfile::default(),
    )
    .expect("approximation");
    let p = &plans[0].paths[0];
    let placement = &sol.layouts[0].placements[0];
    let center = point(placement.x, placement.y);
    assert!(p.distance < 2. * TAU);
    let mut a = p.start;
    for segment in &p.segments {
        let Segment::Line { end: b } = *segment else { panic!("line required") };
        for i in 0..=50 {
            let t = i as f64 / 50.;
            let witness = point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            assert!((length(witness, center) - 2.).abs() <= opts.max_deviation);
        }
        a = b;
    }
    assert_eq!(a, p.start);
    assert_eq!(p.source_segments, vec![0; p.segments.len()]);
    assert!(PrecisionOptions { max_deviation: 0.005, ..opts.clone() }.validate().is_err());
    assert!(project(&square(0., 0., 0.001), None, &opts, &mut 10).is_err());
    assert!(project(&Contour2D::Circle { center, radius: 2. }, None, &opts, &mut 3).is_err());
}

#[test]
fn nesting_dependencies_include_circular_pockets_and_boundary_contacts() {
    let project_ring = |ring| project(&ring, None, &Default::default(), &mut 16).expect("project");
    let mut pocket = project_ring(Contour2D::Circle { center: point(4., 4.), radius: 3. });
    pocket.hole_index = Some(0);
    let mut frame = project_ring(square(0., 0., 8.));
    frame.after.push(0);
    let inside = project_ring(square(3., 3., 2.));
    let tangent = project_ring(square(1., 4., 0.1));
    let outside = project_ring(square(1., 1., 0.1));
    let mut paths = [pocket, frame, inside, tangent, outside];
    checks::dependencies(&mut paths).expect("dependencies");
    assert_eq!(paths[0].after, [2, 3]);
    assert_eq!(paths[1].after, [0]);
}

#[test]
fn rounded_output_must_still_clear_stock_and_other_material() {
    let (problem, _) = nest(square(0., 0., 1.));
    let options = PrecisionOptions {
        linearize: true,
        max_deviation: 1.,
        resolution: Some(1.),
        ..Default::default()
    };
    let part = |x| project(&square(x, 1., 1.), None, &options, &mut 8).expect("square");
    let check = |paths: &[PrecisionPath]| {
        checks::validate(
            paths,
            &problem.bins[0],
            &IrregularOptions { item_spacing: 0.2, bin_spacing: 0.2, ..Default::default() },
            &options,
        )
    };
    assert!(check(&[part(0.25)]).is_err());
    let mut b = part(2.25);
    b.placement_index = 1;
    assert!(check(&[part(1.), b]).is_err());
    let mut b = part(2.75);
    b.placement_index = 1;
    check(&[part(1.), b]).expect("rounded apart");
}

#[test]
fn strict_grid_failure_terminates_precise_stream() {
    let (problem, sol) = nest(square(0., 0., 1.25));
    let options = PrecisionOptions { resolution: Some(1.), ..Default::default() };
    let m = machine();
    let tools = vec![vec![0]];
    let mut stream =
        start_irregular_precise(problem, sol, m, tools, options.clone(), MotionProfile::default())
            .expect("valid setup");
    assert!(
        matches!(stream.next_sheet(),Err(CncError::Geometry(msg)) if msg.contains("sheet 0") && msg.contains("placement 0"))
    );
    assert!(matches!(stream.next_sheet(), Err(CncError::Cancelled)));
    assert!(PrecisionOptions { origin: [f64::INFINITY, 0.], ..options }.validate().is_err());
}

#[test]
fn unrepresentable_transforms_do_not_change_geometry_silently() {
    let distant = PrecisionOptions { origin: [1e16, 1e16], ..Default::default() };
    assert!(project(&square(0., 0., 3.), None, &distant, &mut 16).is_err());
    let arc = Contour2D::Circle { center: point(0., 0.), radius: 3. };
    assert!(project(&arc, None, &distant, &mut 16).is_err());
    let strict = PrecisionOptions { resolution: Some(1.), ..Default::default() };
    assert!(strict.snap(point(1e15, 0.25)).is_err());
}

#[test]
fn repeated_sheet_delivery_matches_collector_and_carries_tool() {
    let (mut problem, _) = nest(square(0., 0., 15.));
    problem.bins[0].quantity = Some(2);
    problem.demands[0].quantity = 2;
    let solution = solve_irregular(problem.clone(), IrregularOptions::default()).expect("solve");
    assert_eq!(solution.layouts.len(), 2);
    let mut m = machine();
    m.change_seconds = 5.;
    let profile = MotionProfile { mounted_tool: Some(0), load_seconds: 7., ..Default::default() };
    let tools = vec![vec![1]];
    let sheets = plan_irregular_precise(
        &problem,
        &solution,
        &m,
        &tools,
        PrecisionOptions::default(),
        profile,
    )
    .expect("collect");
    let mut stream =
        start_irregular_precise(problem, solution, m, tools, PrecisionOptions::default(), profile)
            .expect("start");
    for (i, sheet) in sheets.iter().enumerate() {
        let actual = stream.next_sheet().expect("pull").expect("sheet");
        assert_eq!(actual.route, sheet.route);
        assert_eq!(actual.route.tool_changes, usize::from(i == 0));
        assert_eq!(stream.delivered(), i + 1);
    }
    assert!(stream.next_sheet().expect("done").is_none());
}

#[test]
fn converted_tangent_contacts_are_not_lost_in_the_spatial_index_or_winding_test() {
    let options = PrecisionOptions { output_unit: LengthUnit::Inch, ..Default::default() };
    let triangle = |a, b, c| Contour2D::Polygon { vertices: vec![a, b, c] };
    for (hole, child) in [
        (
            Contour2D::Circle { center: point(4., 5.), radius: 2. },
            triangle(point(4., 7.), point(3.5, 5.5), point(4.5, 5.5)),
        ),
        (
            triangle(point(1., 1.), point(9., 1.), point(1., 9.)),
            triangle(point(3., 7.), point(2., 5.), point(3., 5.)),
        ),
    ] {
        let mut pocket = project(&hole, None, &options, &mut 16).expect("pocket");
        pocket.hole_index = Some(0);
        let part = project(&child, None, &options, &mut 16).expect("nested part");
        let outside = project(&square(8., 8., 1.), None, &options, &mut 16).expect("outside");
        let mut paths = [pocket, part, outside];
        checks::dependencies(&mut paths).expect("dependencies");
        assert_eq!(paths[0].after, [1]);
    }
}

#[test]
fn decimal_grid_allows_midpoints_and_transform_noise_at_zero() {
    let rounded = PrecisionOptions {
        resolution: Some(0.1),
        max_deviation: 0.1,
        linearize: true,
        ..Default::default()
    };
    let p = point(0.25, 0.25);
    let q = rounded.snap(p).expect("decimal midpoint");
    assert!(length(p, q) <= rounded.max_deviation);
    let exact =
        PrecisionOptions { resolution: Some(0.01), origin: [0.3, 0.], ..Default::default() };
    let placement = IrregularPlacement {
        demand_index: 0,
        x: 0.2,
        y: 0.,
        rotation_degrees: 0.,
        mirrored: false,
    };
    let translated =
        PrecisionOptions { origin: [100., 0.], resolution: Some(0.1), ..Default::default() };
    project(&square(100.1, 0., 1.), None, &translated, &mut 8).expect("nonzero cancellation");
    let ring = square(0.1, 0., 1.);
    project(&ring, Some(&placement), &exact, &mut 8).expect("origin cancellation");
    assert!(exact.snap(point(1e-8, 0.)).is_err());
    assert!(
        PrecisionOptions { resolution: Some(1.), ..exact }.snap(point(1e15 + 0.25, 0.)).is_err()
    );
}

#[test]
fn segment_overflow_is_reported_before_any_sheet_can_be_pulled() {
    let (problem, sol) = nest(Contour2D::Circle { center: point(0., 0.), radius: 2. });
    let options = PrecisionOptions { linearize: true, max_deviation: 1e-16, ..Default::default() };
    assert!(matches!(
        start_irregular_precise(
            problem,
            sol,
            machine(),
            vec![vec![0]],
            options,
            Default::default()
        ),
        Err(CncError::InvalidParameter("segment budget"))
    ));
}

#[test]
fn fractional_tool_clearances_and_exact_unit_boundaries() {
    let (problem, _) = nest(square(0., 0., 1.));
    let run = |spacing, clearance, extra| {
        let solution = solve_irregular(
            problem.clone(),
            IrregularOptions { item_spacing: spacing, ..Default::default() },
        )
        .expect("nest");
        let mut m = machine();
        m.tools[0].clearance = clearance;
        let options = PrecisionOptions {
            output_unit: LengthUnit::Inch,
            tool_clearances: extra,
            ..Default::default()
        };
        plan_irregular_precise(&problem, &solution, &m, &[vec![0]], options, Default::default())
    };
    run(25.4, 1, None).expect("exact inch");
    run(3.175, 0, Some(vec![0.125, 0.])).expect("eighth inch");
    assert!(run(3.174, 0, Some(vec![0.125, 0.])).is_err());
    assert!(run(3.175, 1, Some(vec![0., 0.])).is_err());
    assert!(run(3.175, 0, Some(vec![0.])).is_err());
    for invalid in [-0.01, f64::NAN, f64::INFINITY] {
        assert_eq!(
            run(3.175, 0, Some(vec![0.125, invalid])).expect_err("invalid tool clearance"),
            CncError::InvalidParameter("one nonnegative clearance per machine tool")
        );
    }
}

#[test]
fn grid_and_unit_transforms_reject_nonfinite_or_unrepresentable_values() {
    for (step, deviation) in [(1., f64::NAN), (1., -1.), (f64::INFINITY, 1.), (0., 1.)] {
        let opts = PrecisionOptions {
            resolution: Some(step),
            max_deviation: deviation,
            ..Default::default()
        };
        assert!(opts.validate().is_err());
    }
    let inch = PrecisionOptions { source_unit: LengthUnit::Inch, ..Default::default() };
    for (angle, expected) in [
        (180., point(-25.4, 0.)),
        (270., point(0., -25.4)),
        (45., point(25.4 / 2f64.sqrt(), 25.4 / 2f64.sqrt())),
    ] {
        let placement = IrregularPlacement {
            demand_index: 0,
            x: 0.,
            y: 0.,
            rotation_degrees: angle,
            mirrored: false,
        };
        let got = inch.transform(Some(&placement))(point(1., 0.)).expect("rotation");
        assert!(length(got, expected) < 1e-12);
    }
    for p in [point(f64::MAX, 0.), point(0., f64::MAX)] {
        assert_eq!(inch.transform(None)(p), Err(CncError::InvalidParameter("coordinate overflow")));
    }
    let grid = PrecisionOptions {
        resolution: Some(0.1),
        linearize: true,
        max_deviation: 0.2,
        ..Default::default()
    };
    assert!(grid.snap(point(f64::MAX, 0.)).is_err());
    assert!(grid.snap(point(1e12 + 0.25, 1e12 + 0.25)).is_err());
}

#[test]
fn projection_rejects_invalid_arcs_open_rings_and_lost_precision() {
    let exact = PrecisionOptions::default();
    let arc = |start, end, center| Contour2D::Curve {
        start,
        segments: vec![Segment::Arc { center, end, clockwise: false }],
    };
    let origin = point(0., 0.);
    let one = point(1., 0.);
    let huge = point(1e308, 0.);
    for ring in [
        arc(huge, huge, point(-1e308, 0.)),
        arc(origin, one, origin),
        arc(one, point(2., 0.), origin),
        arc(one, point(0., 1.), origin),
        Contour2D::Polygon { vertices: vec![origin, one, point(2., 0.)] },
        square(0., 0., 1e308),
        square(0., 0., 1e170),
    ] {
        assert!(matches!(project(&ring, None, &exact, &mut 8), Err(CncError::Geometry(_))));
    }
    let almost = arc(one, point(0., 1. + 1e-10), origin);
    let fine = PrecisionOptions { linearize: true, max_deviation: 1e-12, ..Default::default() };
    assert!(
        matches!(project(&almost,None,&fine,&mut 8),Err(CncError::Geometry(e)) if e.contains("exceeds tolerance"))
    );
    let far = PrecisionOptions { origin: [1e16, 1e16], ..Default::default() };
    assert!(
        matches!(project(&square(0.,0.,1.),None,&far,&mut 8),Err(CncError::Geometry(e)) if e.contains("lost precision"))
    );
}

#[test]
fn snapping_cannot_erase_or_reverse_a_thin_triangle() {
    let grid = PrecisionOptions {
        resolution: Some(1.),
        linearize: true,
        max_deviation: 1.,
        ..Default::default()
    };
    for vertices in [
        vec![point(0., 0.), point(1., 0.2), point(2., 0.)],
        vec![point(0.1, 0.1), point(0.4, 0.6), point(0.6, 1.1)],
    ] {
        let ring = Contour2D::Polygon { vertices };
        project(&ring, None, &Default::default(), &mut 3).expect("original triangle");
        assert!(
            matches!(project(&ring,None,&grid,&mut 3),Err(CncError::Geometry(e)) if e.contains("collapsed or inverted"))
        );
    }
}

#[test]
fn collection_rejects_missing_tooling_partial_nests_and_bad_coordinates() {
    let (problem, sol) = nest(square(0., 0., 1.25));
    let run = |p: &IrregularProblem, s: &IrregularSolution, tools: &[Vec<usize>], options| {
        plan_irregular_precise(p, s, &machine(), tools, options, Default::default())
    };
    for rows in [vec![], vec![vec![]], vec![vec![0; 9]], vec![vec![2]]] {
        assert!(matches!(
            run(&problem, &sol, &rows, Default::default()),
            Err(CncError::InvalidParameter(_))
        ));
    }
    let tools = [vec![0]];
    let grid = PrecisionOptions { resolution: Some(1.), ..Default::default() };
    assert!(
        matches!(run(&problem,&sol,&tools,grid),Err(CncError::Geometry(e)) if e.contains("sheet 0") && e.contains("placement 0"))
    );
    let far = PrecisionOptions {
        source_unit: LengthUnit::Inch,
        origin: [f64::MAX, 0.],
        ..Default::default()
    };
    assert!(matches!(
        run(&problem, &sol, &tools, far),
        Err(CncError::InvalidParameter("coordinate overflow"))
    ));
    let flat = PrecisionOptions { linearize: true, max_deviation: 0.1, ..Default::default() };
    let output = run(&problem, &sol, &[vec![1, 0]], flat).expect("unsnapped polygon");
    assert_eq!(output[0].paths[0].tool, 1);
    let mut incomplete = problem;
    incomplete.demands[0].quantity = 2;
    incomplete.demands[0].shape.components[0].exterior = square(0., 0., 15.);
    let partial = solve_irregular(incomplete.clone(), Default::default()).expect("partial nest");
    assert!(!partial.feasible);
    assert!(matches!(
        run(&incomplete, &partial, &tools, Default::default()),
        Err(CncError::InvalidParameter(_))
    ));
}

fn semicircle() -> Contour2D {
    let start = point(6., 4.);
    Contour2D::Curve {
        start,
        segments: vec![
            Segment::Arc { center: point(4., 4.), end: point(2., 4.), clockwise: true },
            Segment::Line { end: start },
        ],
    }
}

#[test]
fn clockwise_arc_membership_respects_both_sweep_and_endpoints() {
    let path = |ring| project(&ring, None, &Default::default(), &mut 16).expect("path");
    let mut hole = path(semicircle());
    hole.hole_index = Some(0);
    let mut paths = [
        hole,
        path(square(4., 3., 0.25)),
        path(square(2., 4., 0.25)),
        path(square(4., 6., 0.25)),
        path(square(4., 5., 0.25)),
    ];
    checks::dependencies(&mut paths).expect("winding");
    assert_eq!(paths[0].after, [1, 2]);
    let (problem, sol) = nest(semicircle());
    let sheets = plan_irregular_precise(
        &problem,
        &sol,
        &machine(),
        &[vec![0]],
        Default::default(),
        Default::default(),
    )
    .expect("analytic sheet");
    assert_eq!(sheets[0].paths[0].segments.len(), 2);
}

#[test]
fn projected_frame_keeps_holes_and_excludes_defects_and_other_material() {
    let (mut problem, _) = nest(square(0., 0., 10.));
    problem.demands[0].shape.components[0].holes.push(square(2., 2., 4.));
    let sol = solve_irregular(problem.clone(), Default::default()).expect("frame nest");
    let opts = PrecisionOptions {
        linearize: true,
        resolution: Some(0.1),
        max_deviation: 0.1,
        ..Default::default()
    };
    let mut sheet = plan_irregular_precise(
        &problem,
        &sol,
        &machine(),
        &[vec![0]],
        opts.clone(),
        Default::default(),
    )
    .expect("frame")
    .remove(0);
    assert_eq!(sheet.paths[0].hole_index, Some(0));
    assert_eq!(sheet.route.order, [0, 1]);
    let mut bin = problem.bins.remove(0);
    let part = |x, y| {
        let mut path = project(&square(x, y, 1.), None, &opts, &mut 4).expect("square");
        path.placement_index = 1;
        path
    };
    let limits = IrregularOptions::default();
    let check = |paths: &[PrecisionPath], stock: &crate::irregular::IrregularBin| {
        checks::validate(paths, stock, &limits, &opts)
    };
    sheet.paths.push(part(3., 3.));
    check(&sheet.paths, &bin).expect("pocket insert");
    sheet.paths[2] = part(7., 7.);
    assert!(matches!(check(&sheet.paths,&bin),Err(CncError::Geometry(e)) if e.contains("overlap")));
    sheet.paths[2] = part(18., 18.);
    check(&sheet.paths, &bin).expect("separate material");
    assert!(
        matches!(check(&[part(-1.,0.)],&bin),Err(CncError::Geometry(e)) if e.contains("stock"))
    );
    let mut defect = bin.shape.clone();
    defect.components[0].exterior = Contour2D::Circle { center: point(18.5, 18.5), radius: 0.4 };
    bin.defects.push(defect);
    assert!(
        matches!(check(&sheet.paths,&bin),Err(CncError::Geometry(e)) if e.contains("defect clearance"))
    );
    sheet.paths[0].start = point(-1., -1.);
    assert!(
        matches!(check(&sheet.paths,&bin),Err(CncError::Geometry(e)) if e.contains("topology"))
    );
    bin.shape.components[0].holes.push(square(19., 19., 5.));
    assert!(
        matches!(check(&[part(2.,2.)],&bin),Err(CncError::Geometry(e)) if e.contains("stock or defect"))
    );
}

#[test]
fn empty_sheet_preserves_mounted_tool_and_ties_preserve_the_original_choice() {
    let (problem, solution) = nest(square(0., 0., 1.));
    let mut layout = solution.layouts[0].clone();
    let config = (PrecisionOptions::default(), solution.options);
    let mut profile = MotionProfile { mounted_tool: Some(1), ..Default::default() };
    let mut m = machine();
    // If the overhead dwarfs the feed difference, both total times
    // round to the same finite value. Keep the first approved tool.
    m.engage_seconds = 1e20;
    let sheet = plan_sheet(&problem, &layout, &m, &[vec![0, 1]], &config, &mut profile)
        .expect("equal total");
    assert_eq!(sheet.paths[0].tool, 0);
    assert_eq!(profile.mounted_tool, Some(0));
    layout.placements.clear();
    let empty =
        plan_sheet(&problem, &layout, &m, &[vec![1]], &config, &mut profile).expect("empty");
    assert!(empty.route.order.is_empty());
    assert_eq!(empty.route.total_seconds, 0.);
    assert_eq!(profile.mounted_tool, Some(0));
}

#[test]
fn own_outline_is_never_a_prerequisite_of_its_pocket() {
    let project_ring = |r| project(&r, None, &Default::default(), &mut 12).expect("ring");
    let mut pocket = project_ring(Contour2D::Polygon {
        vertices: vec![point(2., 2.), point(8., 2.), point(2., 8.)],
    });
    pocket.hole_index = Some(0);
    let mut outer = project_ring(Contour2D::Polygon {
        vertices: vec![
            point(8., 8.),
            point(6., 10.),
            point(0., 10.),
            point(0., 0.),
            point(10., 0.),
            point(10., 6.),
        ],
    });
    outer.after.push(0);
    let mut paths = [pocket, outer, project_ring(square(3., 3., 1.))];
    checks::dependencies(&mut paths).expect("nest");
    assert_eq!(paths[0].after, [2]);
    assert_eq!(paths[1].after, [0]);
}
