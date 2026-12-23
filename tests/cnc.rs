#![cfg(feature = "two-d")]

use cut_planning::two_d::{
    CandidateOptions2D, RectDemand2D, Sheet2D, TwoDProblem,
    cnc::{CncError, Machine, Operation, Tool, plan_route, solve_cnc},
};

fn machine(change_seconds: f64) -> Machine {
    Machine {
        tools: vec![
            Tool { feed_per_minute: 60., clearance: 0 },
            Tool { feed_per_minute: 120., clearance: 1 },
        ],
        rapid_per_minute: 60.,
        change_seconds,
        engage_seconds: 2.,
    }
}

fn point(x: u32, tool: usize) -> Operation {
    Operation { tool, start: [x, 0], end: [x, 0], distance: 0., after: vec![] }
}

#[test]
fn straight_cuts_accept_lengths_rounded_by_other_hypot_implementations() {
    let route = |distance| {
        let op = Operation { tool: 0, start: [0, 0], end: [7, 7], distance, after: vec![] };
        plan_route(&machine(0.), &[op])
    };
    // Math.hypot(7, 7) in V8 is one ULP below the correctly rounded diagonal.
    let javascript = 9.899494936611664;
    assert!(javascript < 98f64.sqrt());
    assert_eq!(route(javascript).expect("diagonal").cutting_seconds, javascript);
    for short in [0., 9.8994949, f64::NAN] {
        assert!(matches!(route(short), Err(CncError::InvalidOperation { index: 0, .. })));
    }
}

#[test]
fn tool_cost_can_outweigh_a_shorter_move() {
    let ops = [point(1, 0), point(2, 1), point(3, 0)];
    let short = plan_route(&machine(0.), &ops).expect("short");
    let grouped = plan_route(&machine(10.), &ops).expect("grouped");
    assert_eq!(short.order, [0, 1, 2]);
    assert_eq!((short.rapid_distance, short.tool_changes, short.total_seconds), (3., 2, 9.));
    assert_eq!(grouped.order, [0, 2, 1]);
    assert_eq!((grouped.rapid_distance, grouped.tool_changes, grouped.total_seconds), (4., 1, 20.));
    assert!(grouped.exact_order);
}

#[test]
fn matches_all_valid_permutations_with_dependencies_and_different_exits() {
    let ops = [
        Operation { end: [6, 0], distance: 8., ..point(2, 0) },
        Operation { after: vec![0, 2], ..point(1, 1) },
        Operation { end: [1, 0], distance: 12., ..point(9, 1) },
        point(4, 0),
        Operation { after: vec![3], ..point(7, 1) },
    ];
    let route = plan_route(&machine(3.), &ops).expect("route");
    assert_eq!(route.cutting_seconds, 14.);
    let mut best = f64::INFINITY;
    for a in 0..5 {
        for b in 0..5 {
            for c in 0..5 {
                for d in 0..5 {
                    for e in 0..5 {
                        let order = [a, b, c, d, e];
                        if order.iter().enumerate().any(|(i, &j)| {
                            order[..i].contains(&j)
                                || ops[j].after.iter().any(|p| !order[..i].contains(p))
                        }) {
                            continue;
                        }
                        let mut seconds = 24. + f64::from(ops[a].start[0]);
                        for pair in order.windows(2) {
                            let prev = &ops[pair[0]];
                            let next = &ops[pair[1]];
                            seconds += f64::from(prev.end[0].abs_diff(next.start[0]));
                            if prev.tool != next.tool {
                                seconds += 3.;
                            }
                        }
                        best = best.min(seconds);
                    }
                }
            }
        }
    }
    assert_eq!(route.total_seconds, best);
    assert_eq!(route.order.len(), ops.len());
}

#[test]
fn bounded_greedy_is_deterministic_and_checks_cycles() {
    let mut ops: Vec<_> = (0..20).map(|i| point(i, (i % 2) as usize)).collect();
    ops[0].after = vec![19];
    let route = plan_route(&machine(100.), &ops).expect("long");
    assert_eq!(route, plan_route(&machine(100.), &ops).expect("repeat"));
    assert!(!route.exact_order);
    let mut seen = Vec::new();
    for i in route.order {
        assert!(ops[i].after.iter().all(|p| seen.contains(p)));
        assert!(!seen.contains(&i));
        seen.push(i);
    }
    assert_eq!(seen.len(), ops.len());
    ops[19].after = vec![0];
    assert_eq!(plan_route(&machine(1.), &ops), Err(CncError::Cycle));
    assert_eq!(
        plan_route(&machine(1.), &[Operation { after: vec![1], ..point(0, 0) }, ops[19].clone()]),
        Err(CncError::Cycle)
    );
}

#[test]
fn forced_routes_handle_forward_dependencies_late_forks_and_cycles() {
    let m = machine(10.);
    let mut ops = (0..512).rev().map(|x| point(x, 0)).collect::<Vec<_>>();
    for (i, op) in ops.iter_mut().enumerate().take(511) {
        op.after.push(i + 1);
    }
    let chain = plan_route(&m, &ops).expect("forced order");
    assert_eq!(chain.order, (0..512).rev().collect::<Vec<_>>());
    assert_eq!(chain.rapid_distance, 511.);

    // Release both final operations together. Their indices break the tie.
    ops[0].after = vec![2];
    ops[0].start = [510, 0];
    ops[0].end = [510, 0];
    let fork = plan_route(&m, &ops).expect("two possible orders");
    assert_eq!(&fork.order[510..], &[0, 1]);
    ops[2].after.push(0);
    assert_eq!(plan_route(&m, &ops), Err(CncError::Cycle));
}

#[test]
fn invalid_parameters_do_not_produce_a_partial_route() {
    let m = machine(1.);
    for op in [
        point(0, 2),
        Operation { distance: f64::NAN, ..point(0, 0) },
        Operation { end: [2, 0], ..point(1, 0) },
        Operation { after: vec![0], ..point(1, 0) },
    ] {
        assert!(matches!(plan_route(&m, &[op]), Err(CncError::InvalidOperation { .. })));
    }
    for rapid_per_minute in [f64::NAN, 0., -1., f64::INFINITY, f64::MIN_POSITIVE] {
        assert!(matches!(
            plan_route(&Machine { rapid_per_minute, ..m.clone() }, &[point(50, 0)]),
            Err(CncError::InvalidParameter(_))
        ));
    }
    assert!(plan_route(&m, &vec![point(1, 0); 250_001]).is_err());
    assert_eq!(plan_route(&m, &[]).expect("empty").total_seconds, 0.);
}

fn job() -> TwoDProblem {
    let part =
        RectDemand2D { name: "panel".into(), width: 6, height: 3, quantity: 1, can_rotate: true };
    TwoDProblem {
        sheets: vec![Sheet2D {
            name: "ply".into(),
            width: 7,
            height: 6,
            quantity: Some(1),
            kerf: 0,
            cost: 10.,
            edge_kerf_relief: false,
        }],
        demands: vec![part.clone(), part],
    }
}

#[test]
fn rotated_templates_use_source_rows_and_remap_dependencies() {
    let paths = [vec![point(1, 0), Operation { after: vec![0], ..point(5, 1) }], vec![point(2, 1)]];
    let plan = solve_cnc(job(), Default::default(), &Default::default(), &machine(1.), &paths)
        .expect("complete");
    assert_eq!(plan.packing.solution.total_waste_area, 6);
    assert_eq!(plan.packing.solution.total_kerf_area, 6);
    let schedule = &plan.sheets[0];
    let layout = &plan.packing.solution.layouts[0];
    assert_eq!(schedule.operations.len(), 3);
    for (i, &placement) in schedule.placement_indices.iter().enumerate() {
        let part = &layout.placements[placement];
        assert!(part.rotated);
        let op = &schedule.operations[i];
        let row = plan.packing.demand_indices[0][placement];
        let expected = match (row, op.tool) {
            (0, 0) => 1,
            (0, _) => 5,
            _ => 2,
        };
        assert_eq!(op.start, [part.x + 3, expected]);
        if expected == 5 {
            assert_eq!(op.after, [i - 1]);
        }
    }
    let run = |p, limits, m| solve_cnc(p, Default::default(), &limits, &m, &paths);
    for limits in [
        CandidateOptions2D { max_material_cost: Some(9.), ..Default::default() },
        CandidateOptions2D { max_waste_area: Some(5), ..Default::default() },
    ] {
        assert_eq!(run(job(), limits, machine(1.)), Err(CncError::NoLayout));
    }
    let mut wide = machine(1.);
    wide.tools[1].clearance = 2;
    assert_eq!(run(job(), Default::default(), wide), Err(CncError::NoLayout));
    let mut problem = job();
    problem.sheets[0].edge_kerf_relief = true;
    assert!(run(problem, Default::default(), machine(1.)).is_err());
    assert!(
        solve_cnc(
            job(),
            Default::default(),
            &Default::default(),
            &machine(1.),
            &[vec![point(7, 0)], vec![point(1, 0)]]
        )
        .is_err()
    );
}

#[test]
fn independent_points_do_not_force_a_greedy_detour_at_thirteen() {
    let mut points: Vec<_> = (1..=13).map(|x| point(x, 0)).collect();
    for (op, y) in points.iter_mut().zip([3, 7, 16, 10, 11, 18, 1, 12, 16, 6, 11, 5, 12]) {
        op.start[1] = y;
        op.end = op.start;
    }
    let result = plan_route(&machine(1.), &points).expect("route");
    assert!(result.exact_order, "distance {}", result.rapid_distance);
}

#[test]
fn large_contours_improve_tool_and_travel_overhead() {
    let mut seed = 20261213u32;
    let mut draw = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((u64::from(seed) * u64::from(n)) >> 32) as u32
    };
    let machine = Machine {
        rapid_per_minute: 12000.,
        engage_seconds: 0.,
        change_seconds: 5.,
        tools: vec![Tool { feed_per_minute: 500., clearance: 0 }; 3],
    };
    let mut overhead = 0.;
    for n in [32, 64, 96] {
        for _ in 0..8 {
            let mut ops = Vec::new();
            for i in 0..n {
                let x = draw(2301);
                let y = draw(1121);
                ops.push(Operation {
                    tool: draw(3) as usize,
                    start: [x, y],
                    end: [x + 45, y + 15],
                    distance: 175.,
                    after: if i % 4 == 3 { vec![i - 3, i - 1] } else { vec![] },
                });
            }
            let route = plan_route(&machine, &ops).expect("contours");
            overhead += route.total_seconds - route.cutting_seconds;
            let mut done = vec![false; n];
            for i in route.order {
                assert!(!done[i] && ops[i].after.iter().all(|&j| done[j]));
                done[i] = true;
            }
            assert!(done.into_iter().all(|x| x));
        }
    }
    // Two greedy orders took 3309.00094 seconds before block relocation.
    assert!(overhead < 3309.00094 * 0.95);
}

#[test]
fn reversible_contours_never_lose_to_their_fixed_entry_route() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    for offset in 0..8 {
        let mut contours: Vec<_> = (0..24)
            .map(|i| {
                let x = (37 * i + offset * 17) % 101;
                let y = (29 * i + offset * 3) % 83;
                Contour {
                    points: vec![[x, y], [x + 17, y + 3]],
                    tools: vec![0],
                    ..Default::default()
                }
            })
            .collect();
        for engage_seconds in [1., 1e26] {
            let m = Machine { engage_seconds, ..machine(2.) };
            for path in &mut contours {
                path.reversible = false;
            }
            let fixed = plan_contours(&m, &contours, Default::default()).expect("fixed");
            for path in &mut contours {
                path.reversible = true;
            }
            let free = plan_contours(&m, &contours, Default::default()).expect("reversible");
            assert_eq!(free.route.order.len(), contours.len());
            assert!(free.route.total_seconds <= fixed.route.total_seconds);
        }
    }
}

#[test]
fn mixed_clearance_needs_wide_gap_only_beside_wide_parts() {
    let mut problem = job();
    problem.sheets[0].width = 820;
    problem.sheets[0].height = 100;
    problem.sheets[0].quantity = Some(1);
    for row in &mut problem.demands {
        row.width = 200;
        row.height = 100;
        row.can_rotate = false;
    }
    problem.demands[1].quantity = 3;
    let mut m = machine(1.);
    m.tools[0].clearance = 8;
    m.tools[1].clearance = 2;
    let plan = solve_cnc(
        problem,
        Default::default(),
        &Default::default(),
        &m,
        &[vec![point(0, 0)], vec![point(0, 1)]],
    )
    .expect("job");
    assert_eq!(plan.packing.solution.sheet_count, 1);
    let rows = &plan.packing.demand_indices[0];
    let parts = &plan.packing.solution.layouts[0].placements;
    assert_eq!(parts.len(), 4);
    for (i, a) in parts.iter().enumerate() {
        for (j, b) in parts[..i].iter().enumerate() {
            let gap = m.tools[rows[i]].clearance.max(m.tools[rows[j]].clearance);
            assert!(a.x.abs_diff(b.x) >= 200 + gap);
        }
    }
}

#[test]
fn profiled_loading_acceleration_and_mounted_tool_are_charged() {
    use cut_planning::two_d::cnc::{MotionProfile, plan_profiled_route};
    let profile =
        MotionProfile { rapid_acceleration: Some(1.), load_seconds: 9., mounted_tool: Some(1) };
    let m = machine(10.);
    let r = plan_profiled_route(&m, &[point(4, 0)], profile).expect("timed");
    assert_eq!((r.rapid_seconds, r.tool_changes, r.total_seconds), (5., 1, 26.));
    let mut fast = m.clone();
    fast.rapid_per_minute = 600.;
    assert_eq!(
        plan_profiled_route(&fast, &[point(4, 1)], profile).expect("short move").rapid_seconds,
        4.
    );
    assert!(
        plan_profiled_route(&m, &[], MotionProfile { rapid_acceleration: Some(0.), ..profile })
            .is_err()
    );
}

#[test]
fn tool_entry_direction_and_common_lines_follow_approvals() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let m = machine(50.);
    let lead = Contour {
        points: vec![[10, 0], [1, 0]],
        tools: vec![0, 1],
        reversible: true,
        ..Default::default()
    };
    let border = Contour {
        points: vec![[30, 20], [10, 0], [30, 0]],
        closed: true,
        after: vec![0],
        tools: vec![1],
        ..Default::default()
    };
    let edge = Contour {
        points: vec![[30, 0], [30, 20]],
        tools: vec![1],
        after: vec![1],
        common_line: Some("kerf A".into()),
        reversible: true,
        ..Default::default()
    };
    let mut other = edge.clone();
    other.points.reverse();
    other.after = vec![0];
    let paths = [lead, border, edge, other];
    let r = plan_contours(&m, &paths, Default::default()).expect("grouped");
    assert_eq!(r.paths.len(), 3);
    assert_eq!(r.paths[0].operation.tool, 1);
    assert_eq!(r.paths[0].operation.start, [1, 0]);
    assert_eq!(r.paths[2].sources, [2, 3]);
    assert_eq!(r.paths[2].operation.after, [0, 1]);
    assert_eq!(r.saved_distance, 20.);
    assert_eq!(r.route.order, [0, 1, 2]);
    let mut bad = paths.clone();
    bad[3].tools = vec![0];
    assert!(plan_contours(&m, &bad, Default::default()).is_err());
    let mut separate = paths.clone();
    separate[3].common_line = None;
    assert_eq!(plan_contours(&m, &separate, Default::default()).expect("separate").paths.len(), 4);
    let mut cycle = paths;
    cycle[3].after = vec![2];
    assert!(plan_contours(&m, &cycle, Default::default()).is_err());
}

#[cfg(feature = "irregular")]
#[test]
fn validated_nested_polygons_cut_inner_part_before_hole_and_release() {
    use cut_planning::irregular::*;
    use cut_planning::two_d::cnc::plan_irregular;
    let ring = |lo: f64, hi: f64| serde_json::json!({"kind":"polygon","vertices":[{"x":lo,"y":lo},{"x":hi,"y":lo},{"x":hi,"y":hi},{"x":lo,"y":hi}]});
    let square = |d| serde_json::json!({"components":[{"exterior":ring(0.,d)}]});
    let source:IrregularProblem=serde_json::from_value(serde_json::json!({
        "bins":[{"name":"sheet","shape":square(100.),"quantity":1}],
        "demands":[{"name":"frame","shape":{"components":[{"exterior":ring(0.,100.),"holes":[ring(10.,90.)]}]},"quantity":1},
                   {"name":"inlay","shape":square(40.),"quantity":1}]})).expect("source");
    let mut solution = solve_irregular(source.clone(), Default::default()).expect("nest");
    let tools = [vec![0], vec![0]];
    let result = plan_irregular(&source, &solution, &machine(0.), &tools, 1, Default::default())
        .expect("nested");
    let sheet = &result[0];
    assert_eq!(sheet.plan.route.order.len(), 3);
    let order: Vec<_> = sheet
        .plan
        .route
        .order
        .iter()
        .map(|&i| {
            let path = &sheet.plan.paths[i];
            assert_eq!(path.points.first(), path.points.last());
            path.operation.distance as u32
        })
        .collect();
    assert_eq!(order, [160, 320, 400]);
    for (tooling, scale) in [(&tools, 0), (&[vec![1], vec![0]], 1)] {
        assert!(
            plan_irregular(&source, &solution, &machine(0.), tooling, scale, Default::default())
                .is_err()
        );
    }
    for tools in [vec![], vec![vec![], vec![0]], vec![vec![0; 9], vec![0]], vec![vec![2], vec![0]]]
    {
        assert!(matches!(
            plan_irregular(&source, &solution, &machine(0.), &tools, 1, Default::default()),
            Err(CncError::InvalidParameter(_))
        ));
    }
    let mut separate = source.clone();
    separate.bins[0].shape = serde_json::from_value(square(200.)).expect("large sheet");
    separate.demands[1].shape = serde_json::from_value(square(95.)).expect("outside");
    let side = solve_irregular(separate.clone(), Default::default()).expect("side by side");
    let outside = plan_irregular(&separate, &side, &machine(0.), &tools, 1, Default::default())
        .expect("part outside pocket");
    let hole = outside[0].plan.paths.iter().find(|p| p.operation.distance == 320.).expect("hole");
    assert!(hole.operation.after.is_empty());

    let mut excess = source.clone();
    excess.demands[1].quantity = 6;
    let partial = solve_irregular(excess.clone(), Default::default()).expect("incomplete nest");
    assert!(matches!(
        plan_irregular(&excess, &partial, &machine(0.), &tools, 1, Default::default()),
        Err(CncError::InvalidParameter(_))
    ));
    solution.layouts[0].placements[0].x = 1000.;
    assert!(
        plan_irregular(&source, &solution, &machine(0.), &tools, 1, Default::default()).is_err()
    );
}

#[test]
fn profiled_job_pays_for_each_load_and_keeps_the_tool_between_sheets() {
    use cut_planning::two_d::cnc::{MotionProfile, solve_cnc_profiled};
    let mut p = job();
    p.sheets[0].width = 6;
    p.sheets[0].height = 3;
    p.sheets[0].quantity = Some(2);
    let mut m = machine(15.);
    m.tools[1].clearance = 0;
    let profile =
        MotionProfile { load_seconds: 20., mounted_tool: Some(0), rapid_acceleration: None };
    let paths = [vec![point(0, 1)], vec![point(0, 1)]];
    let plan =
        solve_cnc_profiled(p, Default::default(), &Default::default(), &m, &paths, Some(profile))
            .expect("two sheets");
    assert_eq!(plan.sheets.len(), 2);
    assert_eq!(plan.sheets[0].route.tool_changes, 1);
    assert_eq!(plan.sheets[1].route.tool_changes, 0);
    assert_eq!(plan.total_seconds, 59.);
}

#[test]
fn a_collinear_waypoint_preserves_the_endpoint_distance_bound() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};

    let m = machine(0.);
    for end in 2..=60 {
        let chord = f64::from(end).hypot(f64::from(end));
        for split in 1..end {
            let contour = Contour {
                points: vec![[0, 0], [split, split], [end, end]],
                tools: vec![0],
                ..Default::default()
            };
            let plan = plan_contours(&m, &[contour], Default::default()).expect("straight cut");
            let length = plan.paths[0].operation.distance;
            assert!(length >= chord && length <= chord * (1. + 2. * f64::EPSILON));
        }
    }
    let short = Operation { end: [4, 4], distance: 5., ..point(0, 0) };
    assert!(matches!(plan_route(&m, &[short]), Err(CncError::InvalidOperation { .. })));
}

#[test]
fn invalid_contours_stop_before_any_cut() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let m = machine(1.);
    let c = Contour { tools: vec![0], points: vec![[2, 2], [3, 3]], ..Default::default() };
    for bad in [
        Contour { points: vec![[3, 3], [3, 3]], ..c.clone() },
        Contour { tools: vec![], ..c.clone() },
        Contour { after: vec![1], ..c.clone() },
        Contour { closed: true, ..c.clone() },
        Contour { common_line: Some("unapproved".into()), ..c.clone() },
    ] {
        assert!(plan_contours(&m, &[bad], Default::default()).is_err());
    }
    assert!(plan_contours(&m, &vec![c; 250_001], Default::default()).is_err());
    assert!(plan_contours(&m, &[], Default::default()).expect("empty").paths.is_empty());
}

#[test]
fn sparse_route_is_exact_through_twenty_even_with_forward_references() {
    // Two interleaved chains. The straight route attains both the travel
    // lower bound and the minimum of one tool change.
    for n in 15..=20 {
        let mut ops: Vec<_> = (0..n).rev().map(|x| point(x as u32, usize::from(x >= 8))).collect();
        for (i, op) in ops.iter_mut().enumerate().take(n - 2) {
            op.after = vec![i + 2];
        }
        let best = plan_route(&machine(9.), &ops).expect("chains");
        assert!(best.exact_order);
        assert_eq!(best.order, (0..n).rev().collect::<Vec<_>>());
        assert_eq!(best.total_seconds, (n * 3 + 8) as f64);
        ops[n - 2].after = vec![0];
        ops[n - 1].after = vec![1];
        assert_eq!(plan_route(&machine(9.), &ops), Err(CncError::Cycle));
    }
    let mut wide = vec![point(0, 0); 18];
    for op in &mut wide[1..] {
        op.after = vec![0];
    }
    assert!(!plan_route(&machine(0.), &wide).expect("budget fallback").exact_order);
}

#[test]
fn per_sheet_routes_account_for_loading_and_explicit_material_ceilings() {
    use cut_planning::two_d::cnc::{MotionProfile, solve_cnc_by_sheet_count};
    let mut p = job();
    let s = &mut p.sheets[0];
    s.width = 35;
    s.height = 21;
    s.kerf = 3;
    s.quantity = None;
    p.demands = [(15, 6), (14, 6), (10, 12), (12, 3), (6, 10), (4, 14)]
        .into_iter()
        .map(|(width, height)| RectDemand2D {
            name: "same".into(),
            width,
            height,
            quantity: 1,
            can_rotate: true,
        })
        .collect();
    let paths: Vec<_> = p
        .demands
        .iter()
        .enumerate()
        .map(|(i, d)| {
            vec![Operation { end: [d.width, 0], distance: d.width as f64, ..point(0, i % 2) }]
        })
        .collect();
    let m = Machine {
        tools: vec![
            Tool { feed_per_minute: 2000., clearance: 3 },
            Tool { feed_per_minute: 1500., clearance: 3 },
        ],
        rapid_per_minute: 15000.,
        change_seconds: 10.,
        engage_seconds: 0.25,
    };
    let run = |load_seconds, limits| {
        solve_cnc_by_sheet_count(
            p.clone(),
            Default::default(),
            &limits,
            &m,
            &paths,
            Some(MotionProfile { load_seconds, ..Default::default() }),
        )
    };
    let fast = run(0., Default::default()).expect("two alternatives");
    assert_eq!(fast.iter().map(|j| j.sheets.len()).collect::<Vec<_>>(), [1, 2]);
    assert!(fast[1].total_seconds < fast[0].total_seconds);
    let loaded = run(30., Default::default()).expect("with loading");
    assert!(loaded[0].total_seconds < loaded[1].total_seconds);
    for (i, job) in loaded.iter().enumerate() {
        assert!(
            (job.total_seconds - fast[i].total_seconds - 30. * job.sheets.len() as f64).abs()
                < 1e-8
        );
    }
    let limited =
        run(0., CandidateOptions2D { max_material_cost: Some(10.), ..Default::default() })
            .expect("price cap");
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].sheets.len(), 1);
}

#[cfg(feature = "irregular")]
#[test]
fn off_origin_quarter_turn_stays_on_the_machining_grid() {
    use cut_planning::irregular::*;
    use cut_planning::two_d::cnc::plan_irregular;
    let square = |x: f64, w: f64| {
        serde_json::json!({"components":[{"exterior":{"kind":"polygon","vertices":[
            {"x":x,"y":0.},{"x":x+w,"y":0.},{"x":x+w,"y":w},{"x":x,"y":w}
        ]}}]})
    };
    let source: IrregularProblem = serde_json::from_value(serde_json::json!({
        "bins":[{"name":"sheet","shape":square(0.,1000.),"quantity":1}],
        "demands":[{"name":"panel","shape":square(999900.,100.),"quantity":1,
            "allowed_rotations":[{"start":270.,"end":270.}]}]}))
    .expect("valid square");
    let solution = solve_irregular(source.clone(), Default::default()).expect("nest");
    let sheets =
        plan_irregular(&source, &solution, &machine(0.), &[vec![0]], 10_000, Default::default())
            .expect("on grid");
    assert_eq!(sheets[0].plan.paths[0].operation.distance, 4_000_000.);
}

#[test]
fn reject_invalid_calibration_and_overflow_before_returning_a_route() {
    use cut_planning::two_d::cnc::{MotionProfile, plan_profiled_route};
    let m = machine(1.);
    for bad in [
        Machine { tools: vec![], ..m.clone() },
        Machine { engage_seconds: f64::NAN, ..m.clone() },
        Machine { change_seconds: -1., ..m.clone() },
        Machine { tools: vec![Tool { feed_per_minute: 0., clearance: 0 }], ..m.clone() },
        Machine { tools: vec![Tool { feed_per_minute: f64::INFINITY, clearance: 0 }], ..m.clone() },
    ] {
        assert!(matches!(plan_route(&bad, &[]), Err(CncError::InvalidParameter(_))));
    }
    for profile in [
        MotionProfile { rapid_acceleration: Some(0.), ..Default::default() },
        MotionProfile { rapid_acceleration: Some(f64::NAN), ..Default::default() },
        MotionProfile { load_seconds: -1., ..Default::default() },
        MotionProfile { load_seconds: f64::INFINITY, ..Default::default() },
        MotionProfile { mounted_tool: Some(2), ..Default::default() },
    ] {
        assert_eq!(
            plan_profiled_route(&m, &[point(0, 0)], profile),
            Err(CncError::InvalidParameter("motion profile"))
        );
    }
    let huge = Machine { engage_seconds: f64::MAX, ..m };
    assert!(matches!(
        plan_route(&huge, &[point(0, 0), point(1, 0)]),
        Err(CncError::InvalidParameter(_))
    ));
    let mut two = job();
    two.sheets[0].width = 6;
    two.sheets[0].height = 3;
    two.sheets[0].quantity = Some(2);
    assert_eq!(
        solve_cnc(
            two,
            Default::default(),
            &Default::default(),
            &huge,
            &[vec![point(0, 0)], vec![point(0, 0)]]
        ),
        Err(CncError::InvalidParameter("total time overflow"))
    );
}

#[test]
fn reject_missing_and_oversized_operation_templates() {
    let m = machine(1.);
    let p = point(1, 0);
    for after in [vec![1], vec![0, 0]] {
        assert!(matches!(
            plan_route(&m, &[Operation { after, ..p.clone() }]),
            Err(CncError::InvalidOperation { reason: "prerequisite index", .. })
        ));
    }
    for templates in [
        vec![vec![p.clone()]],
        vec![vec![], vec![p.clone()]],
        vec![vec![p.clone(); 250_001], vec![p.clone()]],
    ] {
        assert!(matches!(
            solve_cnc(job(), Default::default(), &Default::default(), &m, &templates),
            Err(CncError::InvalidParameter(_))
        ));
    }
}

#[test]
fn common_cuts_require_one_matching_reversible_pair() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let m = machine(1.);
    let a = Contour {
        tools: vec![0],
        points: vec![[0, 0], [3, 4]],
        reversible: true,
        common_line: Some("joint".into()),
        ..Default::default()
    };
    let run = |paths: &[Contour]| plan_contours(&m, paths, Default::default());
    for points in [a.points.clone(), vec![[3, 4], [0, 0]]] {
        let plan = run(&[a.clone(), Contour { points, ..a.clone() }]).expect("same line");
        assert_eq!(plan.saved_distance, 5.);
        assert_eq!(plan.paths.len(), 1);
        assert_eq!(plan.paths[0].sources, [0, 1]);
    }
    for second in [
        Contour { points: vec![[1, 0], [4, 4]], ..a.clone() },
        Contour { points: vec![[0, 0], [2, 1], [3, 4]], ..a.clone() },
        Contour { common_line: Some(String::new()), ..a.clone() },
        Contour { after: vec![1], ..a.clone() },
        Contour { after: vec![0, 0, 0], ..a.clone() },
        Contour { closed: true, points: vec![[0, 0], [1, 1], [0, 0]], ..a.clone() },
        Contour { tools: vec![0; 9], ..a.clone() },
        Contour { tools: vec![2], ..a.clone() },
    ] {
        assert!(matches!(
            run(&[a.clone(), second]),
            Err(CncError::InvalidOperation { index: 1, .. })
        ));
    }
    assert!(matches!(run(&vec![a.clone(); 3]), Err(CncError::InvalidOperation { index: 2, .. })));
    assert!(matches!(
        run(&vec![a.clone(); 250_001]),
        Err(CncError::InvalidParameter("contour budget"))
    ));
    let long =
        Contour { points: (0..=4_000_000).map(|x| [x, 0]).collect(), common_line: None, ..a };
    assert!(matches!(run(&[long]), Err(CncError::InvalidParameter("contour budget"))));
}

fn verify_spatial_route(n: usize) {
    use cut_planning::two_d::cnc::{MotionProfile, plan_profiled_route};
    let mut ops: Vec<_> = (0..n)
        .map(|i| {
            let x = ((i * 7919) % n) as u32;
            let start = [x % 500, x / 500];
            Operation {
                start,
                end: start,
                tool: i % 2,
                distance: 0.,
                after: if i % 5 == 0 { vec![i + 1] } else { vec![] },
            }
        })
        .collect();
    let m = machine(30.);
    let profile = MotionProfile {
        rapid_acceleration: Some(10.),
        mounted_tool: Some(1),
        ..Default::default()
    };
    let route = plan_profiled_route(&m, &ops, profile).expect("large sheet");
    assert_eq!(route.order.len(), n);
    assert!(!route.exact_order);
    let mut done = vec![false; n];
    for &i in &route.order {
        assert!(!done[i] && ops[i].after.iter().all(|&j| done[j]));
        done[i] = true;
    }
    assert_eq!(
        route.total_seconds,
        route.rapid_seconds + 30. * route.tool_changes as f64 + 2. * n as f64
    );
    if n < 5000 {
        assert_eq!(route, plan_profiled_route(&m, &ops, profile).expect("repeat"));
        ops[1].after.push(0);
        assert_eq!(plan_route(&m, &ops), Err(CncError::Cycle));
    }
}

#[test]
fn indexed_routes_preserve_dependencies_and_tool_costs() {
    verify_spatial_route(1500);
}

#[test]
#[ignore = "release scale check"]
fn cnc_sheet_scale() {
    for n in [50_000, 250_000] {
        let start = std::time::Instant::now();
        verify_spatial_route(n);
        eprintln!("{n} operations: {:?}", start.elapsed());
    }
}

#[cfg(feature = "irregular")]
#[test]
#[ignore = "release scale check"]
fn perforated_sheet_scale() {
    use cut_planning::irregular::*;
    use cut_planning::two_d::cnc::plan_irregular;
    let ring = |points: &[(u32, u32)]| Contour2D::Polygon {
        vertices: points.iter().map(|&(x, y)| Point2D { x: x.into(), y: y.into() }).collect(),
    };
    let holes: Vec<_> = (0..24)
        .map(|id| {
            let (x, y) = (2 + id % 6 * 4, 2 + id / 6 * 4);
            ring(&[(x, y), (x + 2, y), (x + 2, y + 2), (x, y + 2)])
        })
        .collect();
    let part = Polygon2D { exterior: ring(&[(0, 0), (26, 0), (26, 16), (22, 20), (0, 20)]), holes };
    for (nx, ny) in [(50, 40), (100, 100)] {
        let (w, h) = (nx * 27, ny * 21);
        let quantity = (nx * ny) as usize;
        let stock = ring(&[(0, 0), (w, 0), (w, h), (0, h)]);
        let source: IrregularProblem = serde_json::from_value(serde_json::json!({
            "bins":[{"name":"sheet","shape":{"components":[{"exterior":stock}]},"quantity":1}],
            "demands":[{"name":"plate","shape":{"components":[part]},"quantity":quantity}]
        }))
        .expect("source");
        let start = std::time::Instant::now();
        let solution = solve_irregular(
            source.clone(),
            IrregularOptions { item_spacing: 1., ..Default::default() },
        )
        .expect("nest");
        assert!(solution.feasible);
        let nested = start.elapsed();
        let result =
            plan_irregular(&source, &solution, &machine(0.), &[vec![0]], 1, Default::default())
                .expect("schedule");
        assert_eq!(result.len(), 1);
        let sheet = &result[0];
        assert_eq!(sheet.plan.route.order.len(), 25 * quantity);
        let mut done = vec![false; 25 * quantity];
        for &i in &sheet.plan.route.order {
            assert!(!done[i]);
            assert_eq!(sheet.placement_indices[i], i / 25);
            if i % 25 == 24 {
                assert!(done[i - 24..i].iter().all(|&d| d));
            }
            done[i] = true;
        }
        eprintln!("{quantity} plates: {nested:?} nesting, {:?} total", start.elapsed());
    }
}

#[test]
fn rectangular_candidates_reach_the_planner_above_512_pieces() {
    let mut p = job();
    p.sheets[0].width = 180;
    p.sheets[0].height = 60;
    for part in &mut p.demands {
        part.quantity = 300;
        part.can_rotate = false;
    }
    let plan = solve_cnc(
        p,
        Default::default(),
        &Default::default(),
        &machine(1.),
        &[vec![point(1, 0)], vec![point(3, 0)]],
    )
    .expect("bulk job");
    assert_eq!(plan.sheets.len(), 1);
    let sheet = &plan.sheets[0];
    assert_eq!(sheet.route.order.len(), 600);
    for (index, op) in sheet.operations.iter().enumerate() {
        let part = &plan.packing.solution.layouts[0].placements[index];
        let row = plan.packing.demand_indices[0][index];
        assert_eq!(op.start, [part.x + [1, 3][row], part.y]);
    }
}

#[test]
#[ignore = "release scale check"]
fn rectangular_cnc_scale() {
    let mut p = job();
    p.sheets[0].width = 600;
    p.sheets[0].height = 1500;
    p.sheets[0].quantity = Some(2);
    for part in &mut p.demands {
        part.quantity = 50_000;
        part.can_rotate = false;
    }
    let start = std::time::Instant::now();
    let plan = solve_cnc(
        p,
        Default::default(),
        &Default::default(),
        &machine(1.),
        &[vec![point(1, 0)], vec![point(3, 0)]],
    )
    .expect("production order");
    assert_eq!(plan.sheets.len(), 2);
    for sheet in &plan.sheets {
        assert_eq!(sheet.route.order.len(), 50_000);
        assert_eq!(
            sheet.route.order.iter().copied().collect::<std::collections::BTreeSet<_>>().len(),
            50_000
        );
    }
    eprintln!("100000 rectangular parts in {:?} including routing", start.elapsed());
}

#[test]
fn streaming_keeps_copies_and_profile_and_only_charges_collectors() {
    use cut_planning::two_d::cnc::{CncOptions, MotionProfile, solve_cnc_with_options, start_cnc};
    let mut problem = job();
    problem.sheets[0].width = 6;
    problem.sheets[0].height = 3;
    problem.sheets[0].quantity = Some(4);
    problem.demands.truncate(1);
    problem.demands[0].quantity = 4;
    let paths = vec![vec![point(0, 0), Operation { after: vec![0], ..point(1, 1) }]];
    let machine = machine(7.);
    let profile =
        Some(MotionProfile { mounted_tool: Some(0), load_seconds: 11., ..Default::default() });
    let solve = |config| {
        solve_cnc_with_options(
            problem.clone(),
            Default::default(),
            &Default::default(),
            &machine,
            &paths,
            profile,
            config,
        )
    };
    let expected =
        solve(CncOptions { cache_bytes: 0, ..Default::default() }).expect("without cache");
    assert_eq!(expected, solve(Default::default()).expect("with cache"));
    assert_eq!(
        expected.plan.sheets.iter().map(|s| s.route.tool_changes).collect::<Vec<_>>(),
        [1, 2, 2, 2]
    );
    let small = CncOptions { max_output_operations: 7, ..Default::default() };
    assert_eq!(solve(small), Err(CncError::OutputBudget(8, 4)));
    assert_eq!(
        solve(CncOptions { max_output_prerequisites: 3, ..Default::default() }),
        Err(CncError::OutputBudget(8, 4))
    );
    assert_eq!(
        solve(CncOptions { max_output_operations: 8, max_output_prerequisites: 4, cache_bytes: 1 })
            .expect("exact output caps"),
        expected
    );
    let open = || {
        start_cnc(
            problem.clone(),
            Default::default(),
            &Default::default(),
            machine.clone(),
            paths.clone(),
            profile,
            small,
        )
        .expect("stream")
    };
    let expected = expected.plan;
    let mut stream = open();
    assert_eq!(stream.summary().operation_count, 8);
    assert_eq!(stream.summary().total_seconds, expected.total_seconds);
    for (index, expected_sheet) in expected.sheets.into_iter().enumerate() {
        assert_eq!(stream.delivered(), index);
        let piece = stream.next_sheet().expect("pull").expect("one sheet");
        assert_eq!(piece.plan, expected_sheet);
        assert_eq!(piece.copy_indices, [index]);
        assert_eq!(piece.demand_indices, [0]);
        assert_eq!(piece.layout, expected.packing.solution.layouts[index]);
    }
    assert_eq!(stream.next_sheet(), Ok(None));
    let mut stopped = open();
    assert!(stopped.next_sheet().expect("first sheet").is_some());
    stopped.cancel();
    stopped.cancel();
    assert_eq!(stopped.next_sheet(), Err(CncError::Cancelled));
    assert_eq!(stopped.delivered(), 1);
}

#[test]
#[ignore = "release scale check"]
fn eight_tool_octagon_scale() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let mut m = machine(2.);
    m.tools = (1..=8).map(|n| Tool { feed_per_minute: 60. * f64::from(n), clearance: 0 }).collect();
    let paths: Vec<_> = (0..250_000)
        .map(|i| {
            let x = i % 500 * 4;
            let y = i / 500 * 4;
            Contour {
                points: [[1, 0], [2, 0], [3, 1], [3, 2], [2, 3], [1, 3], [0, 2], [0, 1]]
                    .into_iter()
                    .map(|[dx, dy]| [x + dx, y + dy])
                    .collect(),
                closed: true,
                tools: (0..8).collect(),
                ..Default::default()
            }
        })
        .collect();
    let plan = plan_contours(&m, &paths, Default::default()).expect("eight-tool sheet");
    assert_eq!(plan.route.order.len(), paths.len());
    assert!(plan.paths.iter().all(|p| p.operation.tool == 7 && p.points.len() == 9));
}

#[test]
fn mixed_stock_stream_matches_every_collected_identity() {
    compare_distinct_sheets(2, 3);
}

#[test]
#[ignore = "release scale check"]
fn distinct_sheet_scale_without_route_reuse() {
    compare_distinct_sheets(32, 8192);
}

fn compare_distinct_sheets(rows: usize, passes: usize) {
    use cut_planning::two_d::cnc::{CncOptions, MotionProfile, solve_cnc_with_options, start_cnc};
    let mut p = job();
    let stock = p.sheets[0].clone();
    p.sheets = [82, 83]
        .map(|width| Sheet2D { width, height: 3, quantity: Some(rows / 2), ..stock.clone() })
        .to_vec();
    // Duplicate names and distinct widths. Every panel occupies a full
    // sheet, so no consecutive layouts share a cache key.
    p.demands = (0..rows)
        .map(|i| RectDemand2D { width: 51 + i as u32, can_rotate: false, ..p.demands[0].clone() })
        .collect();
    let templates: Vec<_> = (0..rows)
        .map(|row| {
            (0..passes)
                .map(|i| Operation {
                    after: i.checked_sub(1).into_iter().collect(),
                    ..point((i % 17) as u32, row % 2)
                })
                .collect()
        })
        .collect();
    let m = machine(9.);
    let profile =
        Some(MotionProfile { mounted_tool: Some(1), load_seconds: 12., ..Default::default() });
    let limits = CandidateOptions2D { max_solves: 1, ..Default::default() };
    let uncached = CncOptions { cache_bytes: 0, ..Default::default() };
    let solve = |config| {
        solve_cnc_with_options(
            p.clone(),
            Default::default(),
            &limits,
            &m,
            &templates,
            profile,
            config,
        )
        .expect("collector")
    };
    let reference = solve(uncached);
    assert_eq!(reference, solve(Default::default()));
    let expected = reference.plan;
    assert_eq!(expected.sheets.len(), rows);
    assert!([0, 1].iter().all(|stock| expected.packing.stock_indices.contains(stock)));
    for config in [uncached, CncOptions::default()] {
        let mut stream = start_cnc(
            p.clone(),
            Default::default(),
            &limits,
            m.clone(),
            templates.clone(),
            profile,
            config,
        )
        .expect("stream");
        assert_eq!(stream.summary().total_seconds, expected.total_seconds);
        for (i, sheet) in expected.sheets.iter().enumerate() {
            let actual = stream.next_sheet().expect("pull").expect("sheet");
            assert_eq!(actual.plan, *sheet);
            assert_eq!(actual.layout, expected.packing.solution.layouts[i]);
            assert_eq!(actual.stock_index, expected.packing.stock_indices[i]);
            assert_eq!(actual.demand_indices, expected.packing.demand_indices[i]);
            assert_eq!(actual.copy_indices, expected.packing.copy_indices[i]);
        }
        assert_eq!(stream.next_sheet(), Ok(None));
    }
}

#[test]
fn rejected_sheet_does_not_hide_a_legal_candidate_or_a_cycle() {
    use cut_planning::two_d::cnc::{
        SheetResource, solve_cnc_by_sheet_count_with_options, solve_cnc_with_options,
    };
    let mut p = job();
    let s = &mut p.sheets[0];
    s.width = 35;
    s.height = 21;
    s.kerf = 3;
    s.quantity = None;
    p.demands = [(15, 6), (14, 6), (10, 12), (12, 3), (6, 10), (4, 14)]
        .into_iter()
        .map(|(width, height)| RectDemand2D {
            name: "same".into(),
            width,
            height,
            quantity: 1,
            can_rotate: true,
        })
        .collect();
    // Repeated prerequisites exercise the dependency cap without a huge operation list.
    let mut template = vec![point(0, 0); 1000];
    for op in &mut template[1..] {
        op.after = vec![0; 700];
    }
    let mut paths = vec![template; 6];
    let m = machine(0.);
    let capped = CandidateOptions2D { max_sheet_count: Some(1), ..Default::default() };
    let Err(CncError::SheetCapacity(rejections)) =
        solve_cnc(p.clone(), Default::default(), &capped, &m, &paths)
    else {
        panic!("expected capacity error")
    };
    assert!(!rejections.is_empty());
    assert!(rejections.iter().all(|r| r.sheet_count == 1
        && r.sheet_index == 0
        && r.observed == 6 * 999 * 700
        && r.resource == SheetResource::Prerequisites));
    paths[0][0].after.push(1);
    assert_eq!(solve_cnc(p.clone(), Default::default(), &capped, &m, &paths), Err(CncError::Cycle));
    // A 250,002-operation layout is inadmissible. Every two-sheet split fits.
    let mut chain = vec![point(0, 0); 41_667];
    for (i, op) in chain.iter_mut().enumerate().skip(1) {
        op.after.push(i - 1);
    }
    let paths = vec![chain; 6];
    let expanded = CandidateOptions2D {
        max_sheet_count: Some(2),
        max_waste_area: Some(u64::MAX),
        max_material_cost: Some(20.),
        ..Default::default()
    };
    let plan = solve_cnc_with_options(
        p.clone(),
        Default::default(),
        &expanded,
        &m,
        &paths,
        None,
        Default::default(),
    )
    .expect("two sheets");
    assert_eq!(plan.plan.sheets.len(), 2);
    assert!(
        plan.rejections
            .iter()
            .any(|r| r.resource == SheetResource::Operations && r.observed == 250_002)
    );
    assert!(plan.plan.candidates_scored > 0);
    let by_count = solve_cnc_by_sheet_count_with_options(
        p,
        Default::default(),
        &expanded,
        &m,
        &paths,
        None,
        Default::default(),
    )
    .expect("by count");
    assert_eq!(by_count, [plan]);
}

#[test]
fn large_route_local_search_avoids_512_cliff_and_preserves_dag() {
    use cut_planning::two_d::cnc::{Contour, MotionProfile, plan_contours};
    let mut state = 123456789u64;
    let mut next = |bound: u32| -> u32 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 33) % u64::from(bound)) as u32
    };
    let n = 600usize;
    let ops: Vec<Operation> = (0..n)
        .map(|i| {
            let x = next(2400);
            let y = next(1200);
            let asym = i % 7 == 0;
            Operation {
                tool: i % 2,
                start: [x, y],
                end: if asym { [x + 15, y + 5] } else { [x, y] },
                distance: 20.,
                after: if i > 0 && i % 11 == 0 { vec![i - 1] } else { vec![] },
            }
        })
        .collect();
    let m = Machine {
        tools: vec![
            Tool { feed_per_minute: 6000., clearance: 0 },
            Tool { feed_per_minute: 4000., clearance: 0 },
        ],
        rapid_per_minute: 30_000.,
        change_seconds: 8.,
        engage_seconds: 0.5,
    };
    let route = plan_route(&m, &ops).expect("600 ops route");
    assert_eq!(route.order.len(), n);
    assert!(!route.exact_order);
    let mut done = vec![false; n];
    for &i in &route.order {
        assert!(!done[i] && ops[i].after.iter().all(|&p| done[p]));
        done[i] = true;
    }
    let contours: Vec<Contour> = (0..8)
        .map(|i| Contour {
            points: vec![[i * 10, 0], [i * 10 + 5, 0]],
            closed: false,
            reversible: false,
            tools: vec![0],
            after: vec![],
            common_line: None,
        })
        .collect();
    let cplan = plan_contours(&m, &contours, MotionProfile::default()).expect("single choice");
    assert_eq!(cplan.paths.len(), 8);
}

#[test]
fn cnc_cache_handles_alternating_patterns_and_eviction() {
    use cut_planning::two_d::cnc::{CncOptions, MotionProfile, solve_cnc_with_options};
    let p = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "s".into(),
            width: 100,
            height: 100,
            cost: 1.0,
            quantity: None,
            kerf: 0,
            edge_kerf_relief: false,
        }],
        demands: vec![
            RectDemand2D {
                name: "a".into(),
                width: 100,
                height: 100,
                quantity: 2,
                can_rotate: false,
            },
            RectDemand2D {
                name: "b".into(),
                width: 60,
                height: 60,
                quantity: 2,
                can_rotate: false,
            },
        ],
    };
    let m = machine(5.0);
    let t = vec![vec![point(10, 0)], vec![point(20, 1)]];
    let profile = Some(MotionProfile { mounted_tool: Some(0), ..Default::default() });
    let tight = solve_cnc_with_options(
        p.clone(),
        Default::default(),
        &CandidateOptions2D::default(),
        &m,
        &t,
        profile,
        CncOptions { cache_bytes: 300, ..Default::default() },
    )
    .expect("tight cache with eviction");
    let uncached = solve_cnc_with_options(
        p,
        Default::default(),
        &CandidateOptions2D::default(),
        &m,
        &t,
        profile,
        CncOptions { cache_bytes: 0, ..Default::default() },
    )
    .expect("uncached");
    assert_eq!(tight.plan.total_seconds, uncached.plan.total_seconds);

    // Huge change_seconds must not cause FP-cancellation oscillation or worsen local search.
    let huge_machine = Machine {
        tools: vec![
            Tool { feed_per_minute: 60., clearance: 0 },
            Tool { feed_per_minute: 60., clearance: 0 },
        ],
        rapid_per_minute: 60.,
        change_seconds: 1e12,
        engage_seconds: 0.,
    };
    let huge_ops: Vec<Operation> = (0..32)
        .map(|i| Operation {
            tool: i % 2,
            start: [(i as u32) * 10, (i as u32 % 4) * 10],
            end: [(i as u32) * 10, (i as u32 % 4) * 10],
            distance: 0.,
            after: vec![],
        })
        .collect();
    let huge_route = plan_route(&huge_machine, &huge_ops).expect("huge change_seconds");
    assert_eq!(huge_route.tool_changes, 1);
}

#[cfg(feature = "irregular")]
#[test]
fn precise_irregular_sheet_above_exact_limit_uses_physical_spatial_coords() {
    use cut_planning::irregular::{IrregularProblem, solve_irregular};
    use cut_planning::two_d::cnc::{MotionProfile, PrecisionOptions, plan_irregular_precise};
    let rect = |w: f64| {
        serde_json::json!({"components":[{"exterior":{"kind":"polygon","vertices":[
            {"x":0,"y":0},{"x":w,"y":0},{"x":w,"y":w},{"x":0,"y":w}
        ]}}]})
    };
    let problem: IrregularProblem = serde_json::from_value(serde_json::json!({
        "bins": [{"name": "sheet", "shape": rect(200.), "quantity": 1}],
        "demands": [{"name": "tile", "shape": rect(10.), "quantity": 25}]
    }))
    .expect("irregular problem");
    let solution = solve_irregular(problem.clone(), Default::default()).expect("25 tiles");
    let sheets = plan_irregular_precise(
        &problem,
        &solution,
        &machine(5.),
        &[vec![0]],
        PrecisionOptions::default(),
        MotionProfile::default(),
    )
    .expect("precise route > 20 ops");
    assert_eq!(sheets[0].paths.len(), 25);
    assert!(!sheets[0].route.exact_order);
}

// Entry, direction, tool and order interact. Compare small jobs with every
// combination, and larger ones with each path fixed to its fastest tool.
#[test]
fn small_contour_jobs_choose_the_best_entries_tools_and_order_together() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    fn search(
        m: &Machine,
        paths: &[Contour],
        done: usize,
        last: Option<([u32; 2], usize)>,
        best: &mut f64,
        time: f64,
    ) {
        if done + 1 == 1 << paths.len() {
            *best = best.min(time);
        }
        let gap = |a: [u32; 2], b: [u32; 2]| {
            f64::from(a[0].abs_diff(b[0])).hypot(f64::from(a[1].abs_diff(b[1])))
        };
        for (i, c) in paths.iter().enumerate() {
            if done & (1 << i) != 0 || c.after.iter().any(|p| done & (1 << p) == 0) {
                continue;
            }
            let mut ring = c.points.clone();
            ring.extend(c.closed.then_some(c.points[0]));
            let length: f64 = ring.windows(2).map(|p| gap(p[0], p[1])).sum();
            let ends: Vec<_> = if c.closed {
                c.points.iter().map(|&p| (p, p)).collect()
            } else if c.reversible {
                vec![(c.points[0], c.points[1]), (c.points[1], c.points[0])]
            } else {
                vec![(c.points[0], c.points[1])]
            };
            for &tool in &c.tools {
                for &(start, end) in &ends {
                    let change = last.is_some_and(|(_, old)| old != tool);
                    let cost = gap(last.map_or([0, 0], |l| l.0), start) / m.rapid_per_minute * 60.
                        + if change { m.change_seconds } else { 0. }
                        + m.engage_seconds
                        + length / m.tools[tool].feed_per_minute * 60.;
                    search(m, paths, done | 1 << i, Some((end, tool)), best, time + cost);
                }
            }
        }
    }
    for seed in 0..60u32 {
        let v = |i: u32, n: u32| (seed.wrapping_mul(2_654_435_761).rotate_left(i * 5) >> 7) % n;
        let mut m = machine(f64::from(v(0, 12)));
        m.tools = [40. + f64::from(v(1, 300)), 90., 200.]
            .map(|feed_per_minute| Tool { feed_per_minute, clearance: 0 })
            .to_vec();
        let paths: Vec<_> = (0..4)
            .map(|i| {
                let (x, y) = (v(i + 2, 80), v(i + 9, 80));
                let closed = v(i + 4, 2) == 0;
                let corners = vec![[x, y], [x + 9, y], [x + 9, y + 20], [x, y + 20]];
                Contour {
                    points: if closed { corners } else { vec![[x, y], [x + 30, y + 5]] },
                    closed,
                    reversible: v(i + 3, 3) > 0,
                    tools: vec![v(i, 3) as usize, (v(i, 3) as usize + 1) % 3],
                    after: if i == 3 { vec![v(5, 3) as usize] } else { vec![] },
                    ..Default::default()
                }
            })
            .collect();
        let plan = plan_contours(&m, &paths, Default::default()).expect("contours");
        let mut best = f64::INFINITY;
        search(&m, &paths, 0, None, &mut best, 0.);
        assert!(plan.route.exact_order);
        assert!((plan.route.total_seconds - best).abs() < 1e-9 * best, "seed {seed}");
    }
    let mut m = machine(1.);
    m.tools = [60., 6_000.].map(|f| Tool { feed_per_minute: f, clearance: 0 }).to_vec();
    m.change_seconds = 1_000.;
    let mut paths: Vec<_> = (0..40)
        .map(|i| Contour {
            points: vec![[i * 10, 0], [i * 10, 50]],
            reversible: true,
            tools: vec![0, 1],
            ..Default::default()
        })
        .collect();
    let free = plan_contours(&m, &paths, Default::default()).expect("free tools");
    paths.iter_mut().for_each(|c| c.tools = vec![1]);
    let fast = plan_contours(&m, &paths, Default::default()).expect("fast tool");
    assert!(free.route.total_seconds <= fast.route.total_seconds);
}

#[test]
fn a_shared_line_cannot_wait_for_itself() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let line = |after| Contour {
        points: vec![[0, 0], [9, 0]],
        reversible: true,
        tools: vec![0],
        common_line: Some("edge".into()),
        after,
        ..Default::default()
    };
    let other = Contour { common_line: None, ..line(vec![]) };
    for pair in [[line(vec![2]), line(vec![])], [line(vec![]), line(vec![1])]] {
        let [first, second] = pair;
        let error =
            plan_contours(&machine(0.), &[other.clone(), first, second], Default::default())
                .expect_err("one pass");
        assert!(matches!(error, CncError::InvalidOperation { index: 2, .. }), "{error}");
    }
}

#[test]
fn contour_choices_stay_bounded_and_report_overflow() {
    use cut_planning::two_d::cnc::{Contour, plan_contours};
    let mut m = machine(1.);
    m.tools = [60., 600.].map(|f| Tool { feed_per_minute: f, clearance: 0 }).to_vec();
    let square = |i: u32, tools: Vec<usize>| {
        let (x, y) = (i % 25 * 10, i / 25 * 10);
        Contour {
            points: vec![[x, y], [x + 5, y], [x + 5, y + 5], [x, y + 5]],
            closed: true,
            tools,
            ..Default::default()
        }
    };
    // Too many completed sets, too much work per set, and too many paths to
    // solve exactly or to start from a second tool assignment.
    for (count, tools) in [(14, vec![0]), (20, vec![0, 1]), (600, vec![1, 0])] {
        let paths: Vec<_> = (0..count).map(|i| square(i, tools.clone())).collect();
        let plan = plan_contours(&m, &paths, Default::default()).expect("contours");
        let fixed: Vec<_> = plan.paths.iter().map(|p| p.operation.clone()).collect();
        assert_eq!(plan.route.order.len(), count as usize);
        assert!(
            plan.route.total_seconds <= plan_route(&m, &fixed).expect("route").total_seconds + 1e-6
        );
    }
    m.change_seconds = f64::MAX;
    let alternating = [square(0, vec![0]), square(1, vec![1]), square(2, vec![0])];
    let mut chained = alternating.to_vec();
    chained[1].after = vec![0];
    chained[2].after = vec![1];
    assert!(plan_contours(&m, &alternating, Default::default()).is_ok(), "one change is finite");
    assert_eq!(
        plan_contours(&m, &chained, Default::default()).expect_err("two changes overflow"),
        CncError::InvalidParameter("total time overflow")
    );
}
