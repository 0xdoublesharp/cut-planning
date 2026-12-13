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
    assert!(plan_route(&m, &vec![point(1, 0); 513]).is_err());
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
