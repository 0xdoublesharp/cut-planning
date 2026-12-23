#![cfg(feature = "two-d")]

use cut_planning::two_d::reuse::*;
use cut_planning::two_d::saw_plan::{SawJob2D, SawLayout2D};
use cut_planning::two_d::{
    Placement2D, RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem,
};

fn job(width: u32, height: u32, part_width: u32, part_height: u32, kerf: u32) -> SawJob2D {
    SawJob2D {
        problem: TwoDProblem {
            sheets: vec![Sheet2D {
                name: "stock".into(),
                width,
                height,
                cost: 4.0,
                quantity: Some(1),
                kerf,
                edge_kerf_relief: false,
            }],
            demands: vec![RectDemand2D {
                name: "current".into(),
                width: part_width,
                height: part_height,
                quantity: 1,
                can_rotate: false,
            }],
        },
        layouts: vec![SawLayout2D {
            width,
            height,
            placements: vec![Placement2D {
                name: "current".into(),
                x: 0,
                y: 0,
                width: part_width,
                height: part_height,
                rotated: false,
            }],
        }],
        stock_indices: vec![0],
        demand_indices: vec![vec![0]],
    }
}

fn forecast(width: u32, height: u32, quantity: usize, weight: f64) -> ReuseForecast2D {
    ReuseForecast2D {
        demands: vec![ForecastPart2D { width, height, quantity, can_rotate: false, weight }],
    }
}

#[test]
fn smaller_shaped_physical_offcut_beats_larger_unusable_strip() {
    let options = ReuseOptions2D::default();
    let shaped =
        evaluate_reuse(&job(10, 10, 2, 10, 0), &forecast(8, 8, 1, 3.0), &options).expect("shaped");
    let bigger = evaluate_reuse(&job(30, 4, 1, 4, 0), &forecast(8, 8, 1, 3.0), &options)
        .expect("larger strip");
    assert_eq!(shaped.weighted_fulfillment, 3.0);
    assert_eq!(bigger.weighted_fulfillment, 0.0);
    assert_eq!(shaped.fulfilled_counts, vec![1]);
}

#[test]
fn forecast_rotation_and_kerf_change_real_fulfillment() {
    let options = ReuseOptions2D::default();
    let current = job(12, 8, 2, 8, 1); // Physical remnant is 9x8.
    let mut f = forecast(8, 9, 1, 1.0);
    assert_eq!(evaluate_reuse(&current, &f, &options).expect("fixed").fulfilled_counts, vec![0]);
    f.demands[0].can_rotate = true;
    assert_eq!(evaluate_reuse(&current, &f, &options).expect("rotated").fulfilled_counts, vec![1]);
    let f = forecast(4, 8, 2, 1.0);
    assert_eq!(
        evaluate_reuse(&current, &f, &options).expect("kerf fits").fulfilled_counts,
        vec![2]
    );
    let current = job(12, 8, 2, 8, 2); // 8x8, two 4-wide parts need another kerf.
    assert_eq!(
        evaluate_reuse(&current, &f, &options).expect("kerf prevents reuse").fulfilled_counts,
        vec![1]
    );
}

#[test]
fn zero_invalid_and_bounded_forecasts_are_explicit() {
    let current = job(12, 8, 2, 8, 0);
    let options = ReuseOptions2D::default();
    assert_eq!(
        evaluate_reuse(&current, &forecast(4, 4, 3, 0.0), &options)
            .expect("zero weight")
            .weighted_fulfillment,
        0.0
    );
    assert_eq!(
        evaluate_reuse(&current, &ReuseForecast2D::default(), &options)
            .expect("empty forecast")
            .weighted_fulfillment,
        0.0
    );
    for weight in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            evaluate_reuse(&current, &forecast(4, 4, 1, weight), &options),
            Err(ReuseError2D::InvalidForecast { .. })
        ));
    }
    assert!(matches!(
        evaluate_reuse(&current, &forecast(0, 4, 1, 1.0), &options),
        Err(ReuseError2D::InvalidForecast { .. })
    ));
    let bounded = ReuseOptions2D { max_future_parts: 1, ..options };
    let evaluation = evaluate_reuse(&current, &forecast(2, 2, 20, 1.0), &bounded).expect("bounded");
    assert_eq!(evaluation.placements.len(), 1);
    assert!(evaluation.evaluation_truncated);
}

#[test]
fn reuse_allocations_and_physical_offcuts_are_disjoint() {
    let current = job(20, 20, 4, 4, 1);
    let evaluated = evaluate_reuse(&current, &forecast(3, 3, 20, 1.0), &Default::default())
        .expect("physical reuse");
    for (i, a) in evaluated.offcuts.iter().enumerate() {
        for b in &evaluated.offcuts[i + 1..] {
            let a = a.workpiece.bounds;
            let b = b.workpiece.bounds;
            assert!(
                a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y
            );
        }
    }
    for (i, a) in evaluated.placements.iter().enumerate() {
        let remnant = evaluated.offcuts[a.offcut_index].workpiece.bounds;
        assert!(a.bounds.x >= remnant.x && a.bounds.y >= remnant.y);
        assert!(a.bounds.x + a.bounds.width <= remnant.x + remnant.width);
        assert!(a.bounds.y + a.bounds.height <= remnant.y + remnant.height);
        for b in &evaluated.placements[i + 1..] {
            let (a, b) = (a.bounds, b.bounds);
            assert!(
                a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y
            );
        }
    }
}

#[test]
fn material_budget_rejection_and_source_identity_survive_duplicate_names() {
    let mut current = job(12, 8, 2, 8, 1);
    let strict = ReuseOptions2D { max_material_cost: Some(3.0), ..Default::default() };
    assert!(matches!(
        evaluate_reuse(&current, &forecast(4, 4, 1, 1.0), &strict),
        Err(ReuseError2D::MaterialBudget { .. })
    ));
    current.problem.demands[0].width = 12;
    current.problem.sheets.push(current.problem.sheets[0].clone());
    current.problem.demands.push(current.problem.demands[0].clone());
    let result = solve_2d_with_reuse(
        current.problem.clone(),
        TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, seed: Some(7), ..Default::default() },
        &forecast(4, 4, 2, 1.0),
        &Default::default(),
    )
    .expect("indexed solve");
    assert!(result.solution.sheet_count <= result.baseline_sheet_count);
    assert!(result.solution.total_cost <= result.baseline_material_cost);
    assert_eq!(
        result
            .job
            .demand_indices
            .iter()
            .flatten()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        [0, 1].into()
    );
    assert_eq!(
        result.job.stock_indices.iter().copied().collect::<std::collections::BTreeSet<_>>(),
        [0, 1].into()
    );
    assert_eq!(result.job.problem, current.problem);
    assert!(result.candidate_solves <= 8);
}

#[test]
fn forecast_reranking_improves_fulfillment_within_baseline_material_ceilings() {
    let mut current = job(24, 20, 6, 4, 0);
    current.problem.sheets[0].quantity = Some(3);
    current.problem.demands = [(6, 4), (14, 10), (10, 6), (6, 12)]
        .into_iter()
        .enumerate()
        .map(|(i, (width, height))| RectDemand2D {
            name: format!("part-{i}"),
            width,
            height,
            quantity: 1,
            can_rotate: true,
        })
        .collect();
    let future = forecast(8, 7, 4, 1.0);
    let options = TwoDOptions {
        algorithm: TwoDAlgorithm::MaxRectsBottomLeft,
        seed: Some(7),
        multistart_runs: 1,
        ..Default::default()
    };
    let reuse = ReuseOptions2D { max_candidate_solves: 8, ..Default::default() };
    let result = solve_2d_with_reuse(current.problem.clone(), options.clone(), &future, &reuse)
        .expect("reranked physical solve");
    assert_eq!(result.baseline_evaluation.fulfilled_counts, vec![0]);
    assert!(result.evaluation.fulfilled_counts[0] >= 1);
    assert_eq!(result.solution.sheet_count, 1);
    assert_eq!(result.solution.total_cost, 4.0);
    assert!(result.solution.unplaced.is_empty());
    assert_eq!(
        result,
        solve_2d_with_reuse(current.problem, options, &future, &reuse)
            .expect("deterministic solve")
    );
}

#[test]
fn edge_relief_zero_quantity_and_explicit_sheet_ceiling_are_respected() {
    let mut current = job(12, 8, 2, 8, 2);
    let future = forecast(7, 8, 1, 2.0);
    assert_eq!(
        evaluate_reuse(&current, &future, &Default::default()).expect("no relief").fulfilled_counts,
        vec![0]
    );
    current.problem.sheets[0].edge_kerf_relief = true;
    assert_eq!(
        evaluate_reuse(&current, &future, &Default::default())
            .expect("blade can overhang")
            .fulfilled_counts,
        vec![1]
    );
    assert_eq!(
        evaluate_reuse(&current, &forecast(7, 8, 0, 2.0), &Default::default())
            .expect("zero quantity")
            .fulfilled_counts,
        vec![0]
    );
    assert!(matches!(
        evaluate_reuse(
            &current,
            &future,
            &ReuseOptions2D { max_sheet_count: Some(0), ..Default::default() }
        ),
        Err(ReuseError2D::MaterialBudget { .. })
    ));
}

#[test]
fn input_rotation_geometry_inventory_and_serde_are_validated() {
    let mut current = job(12, 8, 2, 8, 1);
    let f = forecast(4, 4, 1, 1.0);
    current.layouts[0].placements[0].rotated = true;
    assert!(matches!(
        evaluate_reuse(&current, &f, &Default::default()),
        Err(ReuseError2D::Physical(_))
    ));
    current.layouts[0].placements[0].rotated = false;
    current.layouts[0].placements[0].x = 11;
    assert!(matches!(
        evaluate_reuse(&current, &f, &Default::default()),
        Err(ReuseError2D::Physical(_))
    ));
    current.layouts[0].placements[0].x = 0;
    current.problem.sheets[0].quantity = Some(0);
    assert!(matches!(
        evaluate_reuse(&current, &f, &Default::default()),
        Err(ReuseError2D::Physical(_))
    ));
    current.problem.sheets[0].quantity = Some(1);
    let value = evaluate_reuse(&current, &f, &Default::default()).expect("valid");
    assert_eq!(
        value,
        serde_json::from_value::<ReuseEvaluation2D>(
            serde_json::to_value(&value).expect("wire output")
        )
        .expect("wire input")
    );
    assert_eq!(
        f,
        serde_json::from_value::<ReuseForecast2D>(
            serde_json::to_value(&f).expect("forecast output")
        )
        .expect("forecast input")
    );
}

#[test]
fn infeasible_solver_error_retains_type_and_original_demand_name() {
    let mut problem = job(12, 8, 13, 8, 0).problem;
    problem.demands[0].name = "door".into();
    let error = solve_2d_with_reuse(
        problem,
        TwoDOptions::default(),
        &ReuseForecast2D::default(),
        &ReuseOptions2D::default(),
    )
    .expect_err("oversized door must fail");
    let source = std::error::Error::source(&error)
        .and_then(|source| source.downcast_ref::<cut_planning::BinPackingError>());
    assert!(
        matches!(
            source,
            Some(cut_planning::BinPackingError::Infeasible2D { item, width: 13, height: 8 })
                if item == "door"
        ),
        "expected original typed infeasibility, got {error:?}"
    );
}

#[test]
fn malformed_sources_retain_validation_error_and_original_names() {
    for malformed_stock in [false, true] {
        let mut problem = job(12, 8, 2, 8, 0).problem;
        let original_name = if malformed_stock {
            problem.sheets[0].name = "oak panel".into();
            problem.sheets[0].width = 0;
            "oak panel"
        } else {
            problem.demands[0].name = "cabinet door".into();
            problem.demands[0].width = 0;
            "cabinet door"
        };
        let error = solve_2d_with_reuse(
            problem,
            TwoDOptions::default(),
            &ReuseForecast2D::default(),
            &ReuseOptions2D::default(),
        )
        .expect_err("zero dimension must fail");
        let source = std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<cut_planning::BinPackingError>());
        assert!(
            matches!(
                source,
                Some(cut_planning::BinPackingError::InvalidInput(message))
                    if message.contains(original_name)
            ),
            "expected original typed validation error, got {error:?}"
        );
    }
}

#[test]
fn restored_source_order_preserves_ordinary_baseline_cost_bits() {
    let mut problem = job(10, 10, 10, 10, 0).problem;
    problem.demands[0].quantity = 3;
    problem.sheets = [("z", 0.1), ("y", 0.2), ("x", 0.3)]
        .into_iter()
        .map(|(name, cost)| Sheet2D { name: name.into(), cost, ..problem.sheets[0].clone() })
        .collect();
    let options = TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, ..Default::default() };
    let ordinary =
        cut_planning::two_d::solve_2d(problem.clone(), options.clone()).expect("ordinary");
    let reused = solve_2d_with_reuse(
        problem,
        options,
        &ReuseForecast2D::default(),
        &ReuseOptions2D { max_candidate_solves: 1, ..Default::default() },
    )
    .expect("reuse baseline");
    assert_eq!(reused.solution.total_cost.to_bits(), ordinary.total_cost.to_bits());
    assert_eq!(reused.baseline_material_cost.to_bits(), ordinary.total_cost.to_bits());
    assert_eq!(reused.solution.layouts, ordinary.layouts);
    assert_eq!(reused.job.stock_indices, vec![2, 1, 0]);
    assert_eq!(reused.job.demand_indices, vec![vec![0]; 3]);
}

#[test]
fn bounded_reuse_rejects_aggregate_area_overflow_before_solving() {
    let mut problem = job(1_000_000_000, 1_000_000_000, 600_000_000, 600_000_000, 0).problem;
    problem.sheets[0].quantity = None;
    problem.demands[0].quantity = 96;
    assert!(matches!(
        solve_2d_with_reuse(
            problem,
            TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, ..Default::default() },
            &ReuseForecast2D::default(),
            &ReuseOptions2D { max_candidate_solves: 1, ..Default::default() },
        ),
        Err(ReuseError2D::InvalidOption { field: "aggregate sheet area exceeds u64" })
    ));
}

#[test]
fn persisted_reuse_solution_keeps_replayable_forecast_provenance() {
    let current = job(12, 8, 2, 8, 1);
    let future = forecast(4, 8, 2, 1.0);
    let limits = ReuseOptions2D { max_candidate_solves: 1, ..Default::default() };
    let result = solve_2d_with_reuse(
        current.problem,
        TwoDOptions {
            algorithm: TwoDAlgorithm::Guillotine,
            multistart_runs: 1,
            seed: Some(7),
            ..Default::default()
        },
        &future,
        &limits,
    )
    .expect("current solve and forecast");
    let wire = serde_json::to_string(&result).expect("serialize indexed reuse result");
    let restored: ReuseSolution2D =
        serde_json::from_str(&wire).expect("restore indexed reuse result");
    assert_eq!(restored, result);
    let reevaluated = evaluate_reuse(&restored.job, &future, &limits)
        .expect("persisted job independently validates and decomposes");
    assert_eq!(reevaluated.fulfilled_counts, vec![2]);
    assert_eq!(reevaluated, restored.evaluation);
    assert_eq!(restored.job.stock_indices, vec![0]);
    assert_eq!(restored.job.demand_indices, vec![vec![0]]);
}

#[test]
fn terra_batch1_invalid_search_and_cost_limits_are_rejected() {
    let current = job(12, 8, 2, 8, 0);
    let future = forecast(1, 1, 1, 1.0);
    for limits in [
        ReuseOptions2D { max_candidate_solves: 0, ..Default::default() },
        ReuseOptions2D { max_candidate_solves: 9, ..Default::default() },
        ReuseOptions2D { max_future_parts: 0, ..Default::default() },
        ReuseOptions2D { max_future_parts: 513, ..Default::default() },
    ] {
        assert!(matches!(
            evaluate_reuse(&current, &future, &limits),
            Err(ReuseError2D::InvalidOption { field: "search limits" })
        ));
    }
    for cost in [-1.0, f64::NAN, f64::INFINITY] {
        let limits = ReuseOptions2D { max_material_cost: Some(cost), ..Default::default() };
        assert!(matches!(
            evaluate_reuse(&current, &future, &limits),
            Err(ReuseError2D::InvalidOption { field: "max_material_cost" })
        ));
    }
}

#[test]
fn terra_batch1_forecast_limits_report_the_source_index() {
    let current = job(12, 8, 2, 8, 0);
    let options = ReuseOptions2D::default();
    for bad in
        [forecast((1 << 30) + 1, 1, 1, 1.0), forecast(1, 1, 4097, 1.0), forecast(1, 1, 1, 1e101)]
    {
        let future = ReuseForecast2D {
            demands: vec![forecast(1, 1, 1, 1.0).demands[0].clone(), bad.demands[0].clone()],
        };
        assert!(matches!(
            evaluate_reuse(&current, &future, &options),
            Err(ReuseError2D::InvalidForecast { index: 1, .. })
        ));
    }
    let future = ReuseForecast2D { demands: vec![forecast(1, 1, 65, 1.0).demands[0].clone(); 64] };
    assert!(matches!(
        evaluate_reuse(&current, &future, &options),
        Err(ReuseError2D::InvalidForecast { index: 64, .. })
    ));
    let future = ReuseForecast2D { demands: vec![forecast(1, 1, 0, 1.0).demands[0].clone(); 65] };
    assert!(matches!(
        evaluate_reuse(&current, &future, &options),
        Err(ReuseError2D::InvalidForecast { index: 65, .. })
    ));
}

#[test]
fn terra_batch1_zero_weight_does_not_consume_attempts_or_space() {
    let current = job(12, 8, 2, 8, 0);
    let future = ReuseForecast2D {
        demands: vec![
            forecast(10, 8, 4095, 0.0).demands[0].clone(),
            forecast(10, 8, 1, 2.0).demands[0].clone(),
        ],
    };
    let options = ReuseOptions2D { max_future_parts: 1, ..Default::default() };
    let result = evaluate_reuse(&current, &future, &options).expect("zero weight is skipped");
    assert_eq!(result.fulfilled_counts, vec![0, 1]);
    assert_eq!(result.weighted_fulfillment, 2.0);
    assert!(!result.evaluation_truncated);
    assert_eq!(result.placements[0].forecast_index, 1);
}

#[test]
fn terra_batch1_offcut_and_rotated_placement_preserve_geometry_and_source() {
    let current = job(12, 8, 2, 8, 1);
    let mut future = forecast(8, 9, 1, 3.0);
    future.demands[0].can_rotate = true;
    let result =
        evaluate_reuse(&current, &future, &Default::default()).expect("extractable remnant");
    assert_eq!(result.offcuts.len(), 1);
    let offcut = &result.offcuts[0];
    assert_eq!(offcut.stock_index, 0);
    assert_eq!(offcut.kerf, 1);
    assert_eq!(
        (
            offcut.workpiece.bounds.x,
            offcut.workpiece.bounds.y,
            offcut.workpiece.bounds.width,
            offcut.workpiece.bounds.height
        ),
        (3, 0, 9, 8)
    );
    assert_eq!(
        u64::from(offcut.workpiece.bounds.width) * u64::from(offcut.workpiece.bounds.height)
            + 2 * 8
            + 8,
        12 * 8
    );
    assert_eq!(result.placements.len(), 1);
    let placement = &result.placements[0];
    assert_eq!((placement.forecast_index, placement.offcut_index, placement.rotated), (0, 0, true));
    assert_eq!(placement.bounds, offcut.workpiece.bounds);
}

#[test]
fn bounded_reuse_rejects_each_size_and_control_limit() {
    let base = job(12, 8, 2, 8, 0).problem;
    let future = ReuseForecast2D::default();
    let reuse = ReuseOptions2D { max_candidate_solves: 1, ..Default::default() };
    for axis in 0..3 {
        let mut problem = base.clone();
        match axis {
            0 => problem.sheets = vec![problem.sheets[0].clone(); 9],
            1 => problem.demands = vec![problem.demands[0].clone(); 65],
            _ => problem.demands[0].quantity = 129,
        }
        assert!(matches!(
            solve_2d_with_reuse(problem, TwoDOptions::default(), &future, &reuse),
            Err(ReuseError2D::InvalidOption { field: "problem exceeds bounded reuse size" })
        ));
    }
    for (beam_width, multistart_runs) in [(0, 1), (33, 1), (1, 0), (1, 17)] {
        let options = TwoDOptions { beam_width, multistart_runs, ..Default::default() };
        assert!(matches!(
            solve_2d_with_reuse(base.clone(), options, &future, &reuse),
            Err(ReuseError2D::InvalidOption { field: "unbounded solver controls" })
        ));
    }
    for (beam_width, multistart_runs) in [(1, 1), (32, 16)] {
        let options = TwoDOptions {
            beam_width,
            multistart_runs,
            algorithm: TwoDAlgorithm::Guillotine,
            ..Default::default()
        };
        assert!(solve_2d_with_reuse(base.clone(), options, &future, &reuse).is_ok());
    }
}

#[test]
fn reuse_limits_each_job_and_forecast_dimension_axis() {
    let current = job(12, 8, 2, 8, 0);
    for (width, height) in [(1, 0), (1, (1 << 30) + 1)] {
        assert!(matches!(
            evaluate_reuse(&current, &forecast(width, height, 1, 1.0), &Default::default()),
            Err(ReuseError2D::InvalidForecast {
                index: 0,
                reason: "dimensions must be 1 through 2^30"
            })
        ));
    }
    let mut many_sheets = current.clone();
    many_sheets.layouts = vec![current.layouts[0].clone(); 33];
    let mut many_parts = current.clone();
    many_parts.layouts[0].placements = vec![current.layouts[0].placements[0].clone(); 129];
    for oversized in [many_sheets, many_parts] {
        assert!(matches!(
            evaluate_reuse(&oversized, &ReuseForecast2D::default(), &Default::default()),
            Err(ReuseError2D::InvalidOption { field: "job exceeds 32 sheets or 128 placements" })
        ));
    }
    assert!(evaluate_reuse(&current, &forecast(1, 1, 1, 1.0), &Default::default()).is_ok());
}

#[test]
fn saw_mapping_and_geometry_reject_independent_certificate_tampering() {
    use cut_planning::two_d::saw_plan::{SawPlanError2D, plan_saw_cuts};
    let valid = job(12, 8, 2, 8, 0);
    assert!(plan_saw_cuts(&valid, &Default::default()).is_ok());
    let mut cases = Vec::new();
    let mut bad = valid.clone();
    bad.stock_indices.clear();
    cases.push((bad, "one stock and demand map is required per layout"));
    let mut bad = valid.clone();
    bad.demand_indices.clear();
    cases.push((bad, "one stock and demand map is required per layout"));
    let mut bad = valid.clone();
    bad.layouts[0].width += 1;
    cases.push((bad, "layout dimensions differ from source stock"));
    let mut bad = valid.clone();
    bad.layouts[0].height += 1;
    cases.push((bad, "layout dimensions differ from source stock"));
    let mut bad = valid.clone();
    bad.demand_indices[0].clear();
    cases.push((bad, "one demand index is required per placement"));
    let mut bad = valid.clone();
    bad.demand_indices[0][0] = 1;
    cases.push((bad, "demand index out of range"));
    let mut bad = valid.clone();
    let duplicate = bad.layouts[0].placements[0].clone();
    bad.layouts[0].placements.push(duplicate);
    bad.demand_indices[0].push(0);
    cases.push((bad, "demand quantity exceeded"));
    for (bad, expected) in cases {
        assert!(matches!(plan_saw_cuts(&bad, &Default::default()),
            Err(SawPlanError2D::InvalidMapping { sheet_index: 0 | 1, reason }) if reason == expected));
    }
    let mut bad = valid.clone();
    bad.layouts[0].placements[0].y = 1;
    assert!(matches!(
        plan_saw_cuts(&bad, &Default::default()),
        Err(SawPlanError2D::InvalidGeometry {
            sheet_index: 0,
            reason: "finished part extends beyond physical stock"
        })
    ));
}

#[test]
fn slicing_reuse_trials_are_distinct_even_when_the_baseline_is_a_variant() {
    let order = job(20, 10, 10, 10, 0);
    let options = TwoDOptions {
        algorithm: TwoDAlgorithm::GuillotineBestLongSideFit,
        guillotine_required: true,
        ..Default::default()
    };
    let reuse = ReuseOptions2D { max_candidate_solves: 8, ..Default::default() };
    let result = solve_2d_with_reuse(order.problem, options, &ReuseForecast2D::default(), &reuse)
        .expect("cuttable baseline");
    assert_eq!(result.candidate_solves, 7);
}

#[test]
fn forecast_ties_use_larger_area_and_squares_have_no_second_orientation() {
    let mut parts = forecast(4, 4, 1, 1.);
    parts.demands[0].can_rotate = true;
    parts.demands.push(ForecastPart2D {
        width: 5,
        height: 5,
        quantity: 1,
        weight: 1.,
        can_rotate: true,
    });
    parts.demands.push(ForecastPart2D {
        width: 6,
        height: 6,
        quantity: 1,
        weight: 1.,
        can_rotate: true,
    });
    let result =
        evaluate_reuse(&job(10, 5, 5, 5, 0), &parts, &Default::default()).expect("one offcut");
    assert_eq!(result.fulfilled_counts, [0, 1, 0]);
}

#[test]
fn candidate_selection_never_trades_current_copies_for_future_value() {
    let mut p = job(10, 10, 1, 1, 0).problem;
    let (mut rejected, mut physical, mut improved) = (0, 0, 0);
    for (offset, supply, slicing) in
        [(1, Some(1), true), (4, None, true), (9, Some(1), true), (18, Some(1), false)]
    {
        p.demands = (0..5)
            .map(|i| RectDemand2D {
                name: i.to_string(),
                width: 2 + (i * 5 + offset) % 7,
                height: 2 + (i * 3 + offset * 5) % 6,
                quantity: 1,
                can_rotate: true,
            })
            .collect();
        p.sheets[0].quantity = supply;
        let opts = TwoDOptions {
            algorithm: if supply.is_some() {
                TwoDAlgorithm::NextFitDecreasingHeight
            } else {
                TwoDAlgorithm::Auto
            },
            guillotine_required: slicing,
            seed: Some(0),
            ..Default::default()
        };
        let base = cut_planning::two_d::solve_2d(p.clone(), opts.clone()).expect("shelf");
        let result = solve_2d_with_reuse(
            p.clone(),
            opts,
            &forecast(3, 3, 2, 1.),
            &ReuseOptions2D { max_candidate_solves: 8, ..Default::default() },
        )
        .expect("physical shelf");
        let count = |s: &cut_planning::two_d::TwoDSolution| {
            s.unplaced.iter().map(|u| u.quantity).sum::<usize>()
        };
        assert!(count(&result.solution) <= count(&base));
        assert!(result.solution.sheet_count <= base.sheet_count);
        improved += usize::from(count(&result.solution) < count(&base));
        rejected += result.material_rejections;
        physical += result.physical_rejections;
    }
    assert!(physical > 0);
    assert!(improved > 0);
    assert!(rejected > 0);
}

#[test]
fn permuting_sheets_preserves_a_fractional_reuse_budget() {
    let mut j = job(100, 100, 100, 100, 0);
    j.problem.sheets = vec![j.problem.sheets[0].clone(); 3];
    for (i, sheet) in j.problem.sheets.iter_mut().enumerate() {
        sheet.name = format!("stock {i}");
        sheet.cost = [0.1, 0.2, 0.3][i];
    }
    j.problem.demands[0].quantity = 3;
    j.layouts = vec![j.layouts[0].clone(); 3];
    j.demand_indices = vec![vec![0]; 3];
    let future = forecast(10, 10, 1, 1.);
    let limits = ReuseOptions2D { max_material_cost: Some(0.6), ..Default::default() };
    for order in [[0, 1, 2], [2, 1, 0]] {
        j.stock_indices = order.to_vec();
        evaluate_reuse(&j, &future, &limits).expect("affordable in either order");
        let strict =
            ReuseOptions2D { max_material_cost: Some(0.6_f64.next_down()), ..limits.clone() };
        assert!(
            matches!(evaluate_reuse(&j,&future,&strict),Err(ReuseError2D::MaterialBudget{cost,..}) if cost==0.6)
        );
    }
}

// Owning remnants must never make an order fail or cost more than buying stock.
#[test]
fn remnants_never_break_an_order_or_raise_its_price() {
    use cut_planning::two_d::saw_plan::{WorkshopOptions, solve_workshop};
    type Parts<'a> = &'a [(u32, u32, usize, bool)];
    type Case<'a> =
        (u32, &'a [(u32, u32, f64, Option<usize>, bool)], Parts<'a>, &'a [(u32, u32)], usize);
    let cases: [Case<'_>; 5] = [
        // The rack holds two pieces. Remnants used to fill the shortlist.
        (
            2,
            &[(174, 193, 9., None, true), (68, 113, 0., None, true)],
            &[(20, 33, 5, true), (14, 57, 2, true), (43, 31, 5, true), (11, 39, 2, false)],
            &[(111, 96), (82, 55), (15, 85)],
            2,
        ),
        // No packed layout with these remnants could be sawn.
        (
            4,
            &[(122, 113, 18., None, false)],
            &[(12, 31, 1, true), (55, 60, 1, true), (25, 33, 4, false), (21, 9, 1, true)],
            &[(42, 27), (70, 77), (44, 9), (45, 41)],
            512,
        ),
        (
            4,
            &[(69, 182, 8., None, true)],
            &[(43, 57, 5, true)],
            &[(130, 119), (47, 60), (57, 51)],
            3,
        ),
        // The mixed shortlist bought the larger sheet.
        (
            4,
            &[(97, 159, 12., Some(1), false), (145, 74, 3., None, false)],
            &[(48, 15, 3, false), (41, 37, 2, false), (41, 49, 3, true), (19, 40, 1, false)],
            &[(124, 52), (43, 77), (86, 43), (40, 40)],
            512,
        ),
        (
            0,
            &[(127, 93, 15., None, false), (60, 173, 7., None, false)],
            &[(33, 17, 2, true), (43, 35, 3, false), (20, 56, 1, false), (55, 46, 4, false)],
            &[(87, 80), (22, 68)],
            512,
        ),
    ];
    for (kerf, stock, parts, remnants, max_staged_pieces) in cases {
        let problem = TwoDProblem {
            sheets: stock
                .iter()
                .enumerate()
                .map(|(i, &(width, height, cost, quantity, edge_kerf_relief))| Sheet2D {
                    name: format!("F{i}"),
                    width,
                    height,
                    cost,
                    quantity,
                    kerf,
                    edge_kerf_relief,
                })
                .collect(),
            demands: parts
                .iter()
                .enumerate()
                .map(|(i, &(width, height, quantity, can_rotate))| RectDemand2D {
                    name: format!("p{i}"),
                    width,
                    height,
                    quantity,
                    can_rotate,
                })
                .collect(),
        };
        let material = Material { grade: "ply".into(), thickness: 18, grain: Grain::None };
        let inventory = InventoryOrder {
            material: material.clone(),
            kerf,
            available: (1..)
                .zip(remnants)
                .map(|(id, &(width, height))| Remnant {
                    id,
                    material: material.clone(),
                    width,
                    height,
                })
                .collect(),
            next_id: 100,
            forecast: Default::default(),
        };
        let mut options =
            WorkshopOptions { max_staged_pieces, max_layouts: 4, ..Default::default() };
        options.saw.search.max_states = 200;
        options.saw.search.beam_width = 4;
        let bought = solve_workshop(&problem, Default::default(), &options).expect("fresh stock");
        let plan = solve_with_inventory(&problem, &inventory, &options).expect("with remnants");
        assert!(plan.workshop.best.solution.total_cost <= bought.best.solution.total_cost);
        assert_eq!(
            plan.consumed.len()
                + plan
                    .workshop
                    .best
                    .stock_indices
                    .iter()
                    .filter(|&&i| i < problem.sheets.len())
                    .count(),
            plan.workshop.best.solution.sheet_count
        );
    }
}

#[test]
fn a_sheet_ceiling_that_rules_out_remnants_still_allows_fresh_stock() {
    use cut_planning::two_d::saw_plan::WorkshopOptions;
    let mut problem = job(20, 10, 10, 10, 0).problem;
    problem.sheets[0].quantity = None;
    problem.demands[0].quantity = 2;
    let material = Material { grade: "ply".into(), thickness: 18, grain: Grain::None };
    let remnant = |id| Remnant { id, material: material.clone(), width: 10, height: 10 };
    let order = InventoryOrder {
        material: material.clone(),
        kerf: 0,
        available: vec![remnant(1), remnant(2)],
        next_id: 3,
        forecast: Default::default(),
    };
    let mut options = WorkshopOptions::default();
    let free = solve_with_inventory(&problem, &order, &options).expect("two remnants");
    assert_eq!(free.consumed, [1, 2]);
    options.limits.max_sheet_count = Some(1);
    let bought = solve_with_inventory(&problem, &order, &options).expect("one fresh sheet");
    assert!(bought.consumed.is_empty());
    assert_eq!(bought.workshop.best.stock_indices, [0]);
}
