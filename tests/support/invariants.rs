use cut_planning::two_d::{cnc::*, saw_plan::*, spacing::*, *};
use std::collections::BTreeSet;

pub fn check(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let at = |i: usize| u32::from(bytes[i % bytes.len()]);
    let k = at(1) % 5;
    let cols = 1 + at(2) % 4;
    let rows = 1 + at(3) % 3;
    let (w, h) = (10 + at(4), 10 + at(5));
    let width = cols * (w + k) - k + at(6) % 2 * (k + 1);
    let height = rows * (h + k) - k + at(7) % 2 * (k + 1);
    let p = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "s".into(),
            width,
            height,
            kerf: k,
            quantity: None,
            cost: 1.,
            edge_kerf_relief: false,
        }],
        demands: vec![RectDemand2D {
            name: "p".into(),
            width: w,
            height: h,
            quantity: (cols * rows) as usize,
            can_rotate: false,
        }],
    };
    let layout = SawLayout2D {
        width,
        height,
        placements: (0..cols * rows)
            .map(|i| Placement2D {
                x: i % cols * (w + k),
                y: i / cols * (h + k),
                name: "p".into(),
                width: w,
                height: h,
                rotated: false,
            })
            .collect(),
    };
    let opts = SawPlanOptions2D {
        search: SawSearchLimits2D { max_states: 40, beam_width: 4, ..Default::default() },
        objective: SawObjective2D::FewestCuts,
        ..Default::default()
    };
    let job = SawJob2D {
        problem: p.clone(),
        stock_indices: vec![0],
        demand_indices: vec![vec![0; (rows * cols) as usize]],
        layouts: vec![layout],
    };
    let evaluated = evaluate_saw_layouts(&job, &opts).expect("guillotine grid");
    assert!(evaluated.solution.guillotine);
    assert_eq!(evaluated.solution.layouts[0].placements, job.layouts[0].placements);
    let plan = evaluated.plan;
    let root = WorkpieceId2D { sheet_index: 0, bounds: SawRect2D { x: 0, y: 0, width, height } };
    let mut live = BTreeSet::from([root]);
    let area = |r: SawRect2D| u64::from(r.width) * u64::from(r.height);
    let mut loss = 0;
    let mut cuts = 0;
    for op in &plan.operations {
        assert!(live.contains(&op.workpiece));
        if let SawAction2D::Cut { kerf_region, children, .. } = &op.action {
            cuts += 1;
            assert!(live.remove(&op.workpiece));
            loss += area(*kerf_region);
            assert_eq!(
                area(op.workpiece.bounds),
                area(*kerf_region) + children.iter().map(|c| area(c.bounds)).sum::<u64>()
            );
            for &child in children {
                assert!(live.insert(child));
            }
        }
    }
    assert_eq!(cuts, plan.counts.cuts);
    assert!(cuts + 1 >= p.demands[0].quantity);
    assert_eq!(area(root.bounds), loss + live.iter().map(|c| area(c.bounds)).sum::<u64>());
    for part in &job.layouts[0].placements {
        assert!(live.remove(&WorkpieceId2D {
            sheet_index: 0,
            bounds: SawRect2D { x: part.x, y: part.y, width: w, height: h }
        }));
    }

    let gap = Clearance2D { left: at(0) % 8, right: at(1) % 8, top: at(2) % 8, bottom: at(3) % 8 };
    let layout = solve_2d_spaced(&p, &[gap], 0).expect("valid input").expect("unlimited stock");
    // Directional gaps can leave a trim narrower than the blade. A physical
    // schedule is a witness that the packing geometry must accept.
    if !layout.solution.guillotine {
        let spaced = SawJob2D::from_indexed(&p, &layout);
        assert!(plan_saw_cuts(&spaced, &opts).is_err());
    }
    let mut copies = BTreeSet::new();
    for (s, l) in layout.solution.layouts.iter().enumerate() {
        for (i, a) in l.placements.iter().enumerate() {
            assert!(copies.insert(layout.copy_indices[s][i]));
            assert!(a.x + w <= width && a.y + h <= height);
            for b in &l.placements[..i] {
                assert!(
                    a.x.abs_diff(b.x) >= w + k.max(gap.left).max(gap.right)
                        || a.y.abs_diff(b.y) >= h + k.max(gap.top).max(gap.bottom)
                );
            }
        }
    }
    assert_eq!(copies.len(), p.demands[0].quantity);

    let m = Machine {
        tools: vec![Tool { feed_per_minute: 60., clearance: 0 }; 3],
        rapid_per_minute: 60.,
        change_seconds: at(4) as f64,
        engage_seconds: 1.,
    };
    let n = if at(0) % 2 == 0 { 1 + at(1) % 7 } else { 15 + at(1) % 10 } as usize;
    let ops: Vec<_> = (0..n)
        .map(|i| {
            let x = at(4 * i + 2);
            let y = at(4 * i + 3);
            Operation {
                start: [x, y],
                end: [x + 3, y + 4],
                distance: 5.,
                tool: (at(4 * i + 4) % 3) as usize,
                after: if i == 0 || at(4 * i + 5) % 2 == 0 {
                    vec![]
                } else {
                    vec![at(4 * i + 5) as usize % i]
                },
            }
        })
        .collect();
    let route = plan_route(&m, &ops).expect("DAG");
    let mut done = BTreeSet::new();
    let mut prev = None;
    let mut total = 0.;
    for &i in &route.order {
        let op = &ops[i];
        assert!(op.after.iter().all(|p| done.contains(p)) && done.insert(i));
        let start = prev.map_or([0, 0], |p: &Operation| p.end);
        total += 6.
            + f64::from(op.start[0].abs_diff(start[0]))
                .hypot(f64::from(op.start[1].abs_diff(start[1])));
        if prev.is_some_and(|p| p.tool != op.tool) {
            total += m.change_seconds;
        }
        prev = Some(op);
    }
    assert_eq!(done.len(), n);
    assert!((total - route.total_seconds).abs() < 1e-7);
}
