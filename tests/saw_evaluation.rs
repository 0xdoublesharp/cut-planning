#![cfg(feature = "two-d")]
use cut_planning::two_d::{saw_plan::*, *};
fn fixture() -> SawJob2D {
    let problem = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "stock".into(),
            width: 10,
            height: 6,
            cost: 2.5,
            quantity: Some(2),
            kerf: 1,
            edge_kerf_relief: false,
        }],
        demands: vec![
            RectDemand2D { name: "A".into(), width: 4, height: 6, quantity: 1, can_rotate: false },
            RectDemand2D { name: "B".into(), width: 10, height: 6, quantity: 1, can_rotate: false },
        ],
    };
    let layouts = problem
        .demands
        .iter()
        .map(|d| SawLayout2D {
            width: 10,
            height: 6,
            placements: vec![Placement2D {
                name: "forged label".into(),
                x: 0,
                y: 0,
                width: d.width,
                height: d.height,
                rotated: false,
            }],
        })
        .collect();
    SawJob2D { problem, layouts, stock_indices: vec![0, 0], demand_indices: vec![vec![0], vec![1]] }
}
#[test]
fn canonical_metrics_labels_and_plan_order() {
    let evaluated =
        evaluate_saw_layouts(&fixture(), &SawPlanOptions2D::default()).expect("evaluate");
    let s = &evaluated.solution;
    assert_eq!(s.sheet_count, 2);
    assert_eq!(s.total_cost, 5.0);
    assert_eq!(s.layouts.iter().map(|l| l.used_area).sum::<u64>(), 84);
    assert_eq!(
        (
            s.total_waste_area,
            s.total_kerf_area,
            s.max_usable_drop_area,
            s.total_sum_sq_usable_drop_areas
        ),
        (36, 0, 36, 1296)
    );
    assert_eq!(evaluated.demand_indices, vec![vec![1], vec![0]]);
    assert_eq!(s.layouts[0].placements[0].name, "B");
    for piece in &evaluated.plan.workpieces {
        if let Some(id) = piece.finished_part {
            let p = &s.layouts[id.sheet_index].placements[id.placement_index];
            assert_eq!(
                (p.x, p.y, p.width, p.height),
                (
                    piece.id.bounds.x,
                    piece.id.bounds.y,
                    piece.id.bounds.width,
                    piece.id.bounds.height
                )
            );
        }
    }
}
#[test]
fn grouped_huge_partial_quantity() {
    let mut job = fixture();
    job.layouts.truncate(1);
    job.stock_indices.truncate(1);
    job.demand_indices.truncate(1);
    job.problem.demands.truncate(1);
    job.problem.demands[0].quantity = u32::MAX as usize;
    let e = evaluate_saw_layouts(&job, &SawPlanOptions2D::default()).expect("bounded partial");
    assert_eq!(e.solution.unplaced.len(), 1);
    assert_eq!(e.solution.unplaced[0].quantity, u32::MAX as usize - 1);
}
#[test]
fn rejects_forged_constraints() {
    for case in 0..6 {
        let mut j = fixture();
        match case {
            0 => j.demand_indices[0][0] = 99,
            1 => j.layouts[0].placements[0].rotated = true,
            2 => j.problem.sheets[0].quantity = Some(1),
            3 => j.layouts[0].placements[0].x = 9,
            4 => {
                let duplicate = j.layouts[0].placements[0].clone();
                j.layouts[0].placements.push(duplicate);
                j.demand_indices[0].push(0);
            }
            _ => j.stock_indices.clear(),
        };
        assert!(evaluate_saw_layouts(&j, &SawPlanOptions2D::default()).is_err());
    }
}
#[test]
fn aggregate_overflow_is_rejected_but_full_stock_is_valid() {
    let mut j = fixture();
    j.problem.demands.truncate(1);
    j.problem.demands[0].quantity = 32;
    j.problem.sheets[0].quantity = Some(32);
    j.problem.sheets[0].width = 1 << 30;
    j.problem.sheets[0].height = 1 << 30;
    j.problem.sheets[0].kerf = 0;
    let l = SawLayout2D {
        width: 1 << 30,
        height: 1 << 30,
        placements: vec![j.layouts[0].placements[0].clone()],
    };
    j.layouts = vec![l; 32];
    j.stock_indices = vec![0; 32];
    j.demand_indices = vec![vec![0]; 32];
    assert!(matches!(
        evaluate_saw_layouts(&j, &SawPlanOptions2D::default()),
        Err(SawPlanError2D::Accounting(cut_planning::BinPackingError::Unsupported(_)))
    ));
    j.problem.demands[0].width = 1 << 30;
    j.problem.demands[0].height = 1 << 30;
    for l in &mut j.layouts {
        l.placements[0].width = 1 << 30;
        l.placements[0].height = 1 << 30;
    }
    assert_eq!(
        evaluate_saw_layouts(&j, &SawPlanOptions2D::default())
            .expect("zero waste")
            .solution
            .total_waste_area,
        0
    );
    j.problem.sheets[0].cost = f64::MAX;
    assert!(matches!(
        evaluate_saw_layouts(&j, &SawPlanOptions2D::default()),
        Err(SawPlanError2D::Accounting(cut_planning::BinPackingError::Unsupported(_)))
    ));
}

#[test]
fn external_metrics_match_canonical_solver_for_each_drop_threshold() {
    let job = fixture();
    for minimum in [0, 7] {
        let options = SawPlanOptions2D { min_usable_side: minimum, ..Default::default() };
        let evaluated = evaluate_saw_layouts(&job, &options).expect("evaluate").solution;
        let canonical = solve_2d(
            job.problem.clone(),
            TwoDOptions {
                algorithm: TwoDAlgorithm::Guillotine,
                min_usable_side: minimum,
                ..Default::default()
            },
        )
        .expect("canonical solver");
        assert_eq!(evaluated.layouts, canonical.layouts);
        assert_eq!(
            (
                evaluated.total_cost,
                evaluated.total_waste_area,
                evaluated.total_kerf_area,
                evaluated.max_usable_drop_area,
                evaluated.total_sum_sq_usable_drop_areas
            ),
            (
                canonical.total_cost,
                canonical.total_waste_area,
                canonical.total_kerf_area,
                canonical.max_usable_drop_area,
                canonical.total_sum_sq_usable_drop_areas
            )
        );
    }
}
#[test]
fn duplicate_stock_and_demand_labels_preserve_explicit_indices() {
    let mut job = fixture();
    job.problem.sheets.push(job.problem.sheets[0].clone());
    job.stock_indices[1] = 1;
    job.problem.demands[1].name = "A".into();
    let evaluated = evaluate_saw_layouts(&job, &SawPlanOptions2D::default())
        .expect("explicit duplicate labels");
    assert_eq!(evaluated.stock_indices, vec![1, 0]);
    assert_eq!(evaluated.demand_indices, vec![vec![1], vec![0]]);
    for view in &evaluated.plan.sheet_views {
        assert_eq!(view.stock_index, evaluated.stock_indices[view.sheet_index_in_solution]);
    }
}
#[test]
fn public_options_and_problem_boundaries_are_checked() {
    let job = fixture();
    let mut options = SawPlanOptions2D::default();
    options.search.beam_width = 0;
    assert!(matches!(
        evaluate_saw_layouts(&job, &options),
        Err(SawPlanError2D::InvalidOption { .. })
    ));
    let mut job = job;
    job.problem.sheets[0].cost = f64::NAN;
    assert!(job.problem.validate().is_err());
    assert!(matches!(
        evaluate_saw_layouts(&job, &SawPlanOptions2D::default()),
        Err(SawPlanError2D::InvalidProblem(_))
    ));
}

#[test]
fn solve_saw_preserves_indices_and_hard_material_limits() {
    let problem = fixture().problem;
    let run = |limits| solve_saw(&problem, Default::default(), &limits, &Default::default());
    let result = run(Default::default()).expect("compatible schedules");
    assert_eq!(result.solution.total_cost, 5.);
    assert_eq!(result.demand_indices, [vec![1], vec![0]]);
    assert_eq!(result.plan.counts.cuts, 1);
    assert_eq!(
        run(CandidateOptions2D { max_sheet_count: Some(1), ..Default::default() }),
        Err(SawPlanError2D::NoLayout)
    );
}

#[test]
fn saw_ranking_matches_individually_replayed_alternatives() {
    let mut p = fixture().problem;
    p.sheets[0].width = 23;
    p.sheets[0].height = 17;
    p.sheets[0].quantity = None;
    let limits = CandidateOptions2D {
        max_solves: 12,
        max_sheet_count: Some(8),
        max_waste_area: Some(5000),
        max_material_cost: Some(20.),
    };
    let packing = TwoDOptions { guillotine_required: true, ..Default::default() };
    let mut saw = SawPlanOptions2D { objective: SawObjective2D::FewestCuts, ..Default::default() };
    saw.search.max_states = 0;
    let rank = |plan: &SawPlan2D| {
        let c = plan.counts;
        (c.cuts, plan.effort_score, c.initial_setups + c.setup_changes, c.rotations, c.handling)
    };
    let mut alternatives = 0;
    for offset in 0..8 {
        p.demands = (0..6)
            .map(|i| RectDemand2D {
                name: i.to_string(),
                width: 3 + (i * 7 + offset) % 13,
                height: 2 + (i * 3 + offset * 5) % 12,
                quantity: 1,
                can_rotate: true,
            })
            .collect();
        let selected = solve_saw(&p, packing.clone(), &limits, &saw).expect("physical winner");
        for candidate in solve_2d_candidates(&p, packing.clone(), &limits).expect("layouts") {
            let job = SawJob2D::from_indexed(&p, &candidate);
            let plan = plan_saw_cuts(&job, &saw).expect("full blade width");
            alternatives += 1;
            assert!(rank(&selected.plan) <= rank(&plan));
            if rank(&selected.plan) == rank(&plan) {
                assert!(!candidate.solution.is_better_than(&selected.solution));
            }
        }
    }
    assert!(alternatives > 8);
}
