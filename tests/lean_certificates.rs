#![cfg(all(feature = "one-d", feature = "two-d"))]
//! Generate planner fixtures and optionally verify them against the packing proofs on Scratch.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use cut_planning::cut_plan::CutPlanError;
use cut_planning::one_d::cut_plan::{self as bar_plan, CutPlanOptions1D, CutStep1D};
use cut_planning::two_d::cut_plan::{
    self as sheet_plan, CutPlanOptions2D, CutPlanPreset2D, CutStep2D,
};
use cut_planning::two_d::reuse::{
    ForecastPart2D, ReuseError2D, ReuseForecast2D, ReuseOptions2D, evaluate_reuse,
    solve_2d_with_reuse,
};
use cut_planning::two_d::saw_plan::{
    SawAction2D, SawJob2D, SawLayout2D, SawMachine2D, SawPlanOptions2D, SawRect2D,
    SawSearchLimits2D, plan_saw_cuts,
};

use cut_planning::one_d::{CutDemand1D, OneDOptions, OneDProblem, Stock1D, solve_1d};
use cut_planning::two_d::{
    Placement2D, RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem, solve_2d,
};
use serde::Serialize;
use serde_json::{Value, json};

fn certificate(
    dimension: &str,
    label: impl Into<String>,
    problem: &impl Serialize,
    solution: &impl Serialize,
) -> Value {
    json!({
        "dimension": dimension,
        "label": label.into(),
        "problem": problem,
        "solution": solution,
        "accepted": true,
    })
}

fn reject(cases: &mut Vec<Value>, source: &Value, label: &str, mutate: impl FnOnce(&mut Value)) {
    let mut forged = source.clone();
    forged["label"] = json!(label);
    forged["accepted"] = json!(false);
    mutate(&mut forged);
    cases.push(forged);
}

fn saw_schedule_cases(cases: &mut Vec<Value>) {
    let mut job = SawJob2D {
        problem: TwoDProblem {
            sheets: vec![Sheet2D {
                name: "board".into(),
                width: 11,
                height: 4,
                cost: 1.0,
                quantity: Some(1),
                kerf: 1,
                edge_kerf_relief: false,
            }],
            demands: vec![RectDemand2D {
                name: "panel".into(),
                width: 5,
                height: 4,
                quantity: 2,
                can_rotate: false,
            }],
        },
        layouts: vec![SawLayout2D {
            width: 11,
            height: 4,
            placements: [0, 6]
                .into_iter()
                .map(|x| Placement2D {
                    name: "panel".into(),
                    x,
                    y: 0,
                    width: 5,
                    height: 4,
                    rotated: false,
                })
                .collect(),
        }],
        stock_indices: vec![0],
        demand_indices: vec![vec![0, 0]],
    };
    let options = SawPlanOptions2D::default();
    let solution = plan_saw_cuts(&job, &options).expect("table saw fixture should plan");
    assert_eq!(solution.counts.cuts, 1);
    let cut = solution
        .operations
        .iter()
        .position(|operation| matches!(operation.action, SawAction2D::Cut { .. }))
        .expect("cut operation");
    let input = json!({ "job": job, "options": options });
    let valid = certificate(
        "saw_plan",
        "saw table schedule with exact child workpieces",
        &input,
        &solution,
    );
    reject(cases, &valid, "saw cut setting differs from stop and blade offset", |case| {
        case["solution"]["operations"][cut]["action"]["setting"] = json!(4);
    });
    reject(cases, &valid, "saw operation refers to a different creating cut", |case| {
        case["solution"]["operations"][cut]["depends_on"] = json!(1);
    });
    reject(cases, &valid, "saw operation consumed workpiece without handling", |case| {
        case["solution"]["operations"].as_array_mut().expect("saw operations").remove(0);
    });
    reject(cases, &valid, "saw emitted wrong child geometry", |case| {
        case["solution"]["operations"][cut]["action"]["children"][0]["bounds"]["width"] = json!(4);
    });
    cases.push(valid);

    job.problem.sheets[0].width = 6;
    job.problem.sheets[0].height = 6;
    job.problem.sheets[0].kerf = 2;
    job.problem.sheets[0].edge_kerf_relief = true;
    job.problem.demands[0].height = 6;
    job.layouts[0].width = 6;
    job.layouts[0].height = 6;
    job.layouts[0].placements[0].height = 6;
    job.layouts[0].placements.truncate(1);
    job.demand_indices[0].truncate(1);
    let options =
        SawPlanOptions2D { machine: SawMachine2D::PanelSaw, ..SawPlanOptions2D::default() };
    let solution = plan_saw_cuts(&job, &options).expect("panel saw with clipped edge relief");
    assert_eq!(solution.counts.cuts, 1);
    let input = json!({ "job": job, "options": options });
    let valid =
        certificate("saw_plan", "saw panel schedule clips the blade at an edge", &input, &solution);
    reject(cases, &valid, "saw panel schedule clips blade on stock that forbids relief", |case| {
        case["problem"]["job"]["problem"]["sheets"][0]["edge_kerf_relief"] = json!(false);
    });
    cases.push(valid);
}

fn bar_problem(length: u32, piece: u32, quantity: usize) -> OneDProblem {
    OneDProblem {
        stock: vec![Stock1D {
            name: "bar".into(),
            length,
            kerf: 0,
            trim: 0,
            cost: 2.0,
            available: Some(1),
        }],
        demands: vec![CutDemand1D { name: "rail".into(), length: piece, quantity }],
    }
}

fn sheet_problem(stock: (u32, u32), piece: (u32, u32), quantity: usize) -> TwoDProblem {
    TwoDProblem {
        sheets: vec![Sheet2D {
            name: "sheet".into(),
            width: stock.0,
            height: stock.1,
            cost: 2.0,
            quantity: Some(1),
            kerf: 0,
            edge_kerf_relief: false,
        }],
        demands: vec![RectDemand2D {
            name: "panel".into(),
            width: piece.0,
            height: piece.1,
            quantity,
            can_rotate: false,
        }],
    }
}

fn reuse_cases(cases: &mut Vec<Value>) {
    let mut problem = sheet_problem((8, 4), (2, 4), 1);
    problem.sheets[0].kerf = 1;
    let forecast = ReuseForecast2D {
        demands: vec![ForecastPart2D {
            width: 2,
            height: 4,
            quantity: 2,
            can_rotate: false,
            weight: 3.0,
        }],
    };
    // One candidate makes the returned selected job the baseline witness too.
    let options = ReuseOptions2D { max_candidate_solves: 1, ..ReuseOptions2D::default() };
    let solver = TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, ..TwoDOptions::default() };
    let output = solve_2d_with_reuse(problem.clone(), solver, &forecast, &options)
        .expect("reuse solver leaves an offcut");
    assert!(output.solution.unplaced.is_empty());
    let evaluation = evaluate_reuse(&output.job, &forecast, &options).expect("offcut evaluation");
    assert_eq!(evaluation, output.evaluation);
    assert_eq!(evaluation.fulfilled_counts, [2]);
    assert_eq!(evaluation.placements.len(), 2);
    let saw_options = SawPlanOptions2D {
        search: SawSearchLimits2D {
            max_states: 0,
            baseline_max_states: 10_000,
            ..SawSearchLimits2D::default()
        },
        ..SawPlanOptions2D::default()
    };
    let saw_plan = plan_saw_cuts(&output.job, &saw_options).expect("saw witness for reuse");
    let blade_strip = SawRect2D { x: 2, y: 0, width: 1, height: 4 };
    assert!(saw_plan.operations.iter().any(|operation| {
        matches!(operation.action, SawAction2D::Cut { kerf_region, .. } if kerf_region == blade_strip)
    }));
    let input = json!({
        "job": output.job, "forecast": forecast, "options": options, "saw_plan": saw_plan,
    });
    let valid =
        certificate("reuse_eval_2d", "reuse evaluates two future parts", &input, &evaluation);
    reject(cases, &valid, "reuse future placements overlap", |case| {
        let placements = &mut case["solution"]["placements"];
        placements[1] = placements[0].clone();
    });
    reject(cases, &valid, "reuse weighted fulfillment is wrong", |case| {
        case["solution"]["weighted_fulfillment"] = json!(3);
    });
    reject(cases, &valid, "reuse claims blade-removed kerf as a forecast offcut", |case| {
        case["problem"]["forecast"]["demands"][0]["width"] = json!(1);
        let output = &mut case["solution"];
        output["offcuts"][0]["workpiece"]["bounds"] = json!(blade_strip);
        let placements = output["placements"].as_array_mut().expect("future placements");
        placements.truncate(1);
        placements[0]["bounds"] = json!(blade_strip);
        output["fulfilled_counts"] = json!([1]);
        output["weighted_fulfillment"] = json!(3);
    });
    cases.push(valid);

    let input = json!({
        "problem": problem, "forecast": forecast, "options": options, "saw_plan": saw_plan,
    });
    let valid = certificate(
        "reuse_solve_2d",
        "reuse certifies selected and baseline layouts",
        &input,
        &output,
    );
    reject(cases, &valid, "reuse selected stock exceeds material ceiling", |case| {
        case["problem"]["options"]["max_material_cost"] = json!(1);
    });
    cases.push(valid);

    let budget = ReuseOptions2D { max_material_cost: Some(1.0), ..options.clone() };
    assert!(matches!(
        evaluate_reuse(&output.job, &forecast, &budget),
        Err(ReuseError2D::MaterialBudget { sheet_count: 1, cost }) if cost == 2.0
    ));
    let mut invalid = forecast.clone();
    invalid.demands[0].width = 0;
    assert!(matches!(
        evaluate_reuse(&output.job, &invalid, &options),
        Err(ReuseError2D::InvalidForecast { index: 0, .. })
    ));
    let options = ReuseOptions2D { max_future_parts: 0, ..options };
    assert!(matches!(
        solve_2d_with_reuse(problem, TwoDOptions::default(), &forecast, &options),
        Err(ReuseError2D::InvalidOption { field: "search limits" })
    ));
}

fn legacy_cut_plan_cases(cases: &mut Vec<Value>) {
    let mut bars = bar_problem(11, 4, 2);
    bars.stock[0].kerf = 1;
    bars.stock[0].trim = 1;
    let result = solve_1d(bars.clone(), OneDOptions::default()).expect("cut-plan bar packing");
    let options = CutPlanOptions1D {
        cut_cost: Some(1.25),
        fence_reset_cost: Some(0.5),
        ..CutPlanOptions1D::default()
    };
    let plan = bar_plan::plan_cuts(&bars, &result, &options).expect("bar cut plan");
    let cut = plan.bar_plans[0]
        .steps
        .iter()
        .position(|step| matches!(step, CutStep1D::Cut { .. }))
        .expect("bar separating cut");
    let input = json!({ "problem": bars, "solution": result, "options": options });
    let valid = certificate("cut_plan_1d", "legacy chop saw replays kerf with trim", &input, &plan);
    reject(cases, &valid, "legacy chop saw forges cut position", |case| {
        case["solution"]["bar_plans"][0]["steps"][cut]["position"] = json!(0);
    });
    reject(cases, &valid, "legacy chop saw forges total cost", |case| {
        case["solution"]["total_cost"] = json!(0);
    });
    cases.push(valid);

    let mut prepared = bar_problem(100, 90, 1);
    prepared.stock[0].trim = 10;
    let exact = solve_1d(prepared.clone(), OneDOptions::default()).expect("prepared bar");
    let plan = bar_plan::plan_cuts(&prepared, &exact, &options).expect("prepared cut plan");
    assert!(plan.bar_plans[0].steps.is_empty());
    assert_eq!(plan.total_cost, 0.);
    cases.push(certificate(
        "cut_plan_1d",
        "prepared bar needs no further separation",
        &json!({ "problem": prepared, "solution": exact, "options": options }),
        &plan,
    ));

    let defaults = CutPlanOptions1D::default();
    let default_plan =
        bar_plan::plan_cuts(&bars, &result, &defaults).expect("bar plan with default prices");
    assert_eq!(default_plan.effective_costs.fence_reset_cost, 0.3);
    let input = json!({ "problem": bars, "solution": result, "options": defaults });
    let mut non_dyadic = certificate(
        "cut_plan_1d",
        "legacy chop saw rejects default 0.3 reset cost",
        &input,
        &default_plan,
    );
    non_dyadic["accepted"] = json!(false);
    non_dyadic["rejection"] = json!(concat!(
        "options.fence_reset_cost: exact binary64 certification requires nonnegative dyadic ",
        "prices and costs (integers or multiples of 2^-k with k ≤ 16)"
    ));
    cases.push(non_dyadic);

    let options = CutPlanOptions1D { cut_cost: Some(-1.0), ..options };
    assert!(matches!(
        bar_plan::plan_cuts(&bars, &result, &options),
        Err(CutPlanError::InvalidOptions(_))
    ));

    let sheets = sheet_problem((6, 2), (2, 2), 2);
    let solver = TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, ..TwoDOptions::default() };
    let result = solve_2d(sheets, solver.clone()).expect("cut-plan sheet packing");
    assert!(result.guillotine && result.unplaced.is_empty());
    let prices = CutPlanOptions2D {
        cut_cost: Some(1.0),
        fence_reset_cost: Some(0.5),
        rotate_cost: Some(2.0),
        tool_up_down_cost: Some(0.25),
        travel_cost: Some(0.125),
        ..CutPlanOptions2D::default()
    };
    for preset in [CutPlanPreset2D::TableSaw, CutPlanPreset2D::PanelSaw, CutPlanPreset2D::CncRouter]
    {
        let options = CutPlanOptions2D { preset, ..prices };
        let plan = sheet_plan::plan_cuts(&result, &options).expect("legacy sheet cut plan");
        let input = json!({ "solution": result, "options": options });
        let valid = certificate(
            "cut_plan_2d",
            format!("legacy {preset:?} produces all parts"),
            &input,
            &plan,
        );
        if preset == CutPlanPreset2D::CncRouter {
            let lift = plan.sheet_plans[0]
                .steps
                .iter()
                .rposition(|step| matches!(step, CutStep2D::ToolUp))
                .expect("router lifts tool");
            reject(cases, &valid, "legacy router tool sequence is unbalanced", |case| {
                case["solution"]["sheet_plans"][0]["steps"][lift] = json!({ "kind": "tool_down" });
            });
        } else {
            let cut = plan.sheet_plans[0]
                .steps
                .iter()
                .position(|step| matches!(step, CutStep2D::Cut { .. }))
                .expect("sheet separating cut");
            reject(cases, &valid, &format!("legacy {preset:?} moves the cut"), |case| {
                case["solution"]["sheet_plans"][0]["steps"][cut]["position"] = json!(0);
            });
        }
        reject(cases, &valid, &format!("legacy {preset:?} forges total cost"), |case| {
            case["solution"]["total_cost"] = json!(0);
        });
        cases.push(valid);
    }
    let options =
        CutPlanOptions2D { travel_cost: Some(f64::INFINITY), ..CutPlanOptions2D::default() };
    assert!(matches!(
        sheet_plan::plan_cuts(&result, &options),
        Err(CutPlanError::InvalidOptions(_))
    ));

    let mut sheets = sheet_problem((48, 10), (24, 10), 2);
    sheets.sheets[0].kerf = 1;
    sheets.sheets[0].edge_kerf_relief = true;
    let result = solve_2d(sheets, solver).expect("edge-relief guillotine packing");
    assert!(result.unplaced.is_empty());
    assert_eq!(result.sheet_count, 1);
    let width = result.layouts[0].width;
    assert_eq!(width, 48);
    let options = CutPlanOptions2D { preset: CutPlanPreset2D::CncRouter, ..prices };
    let plan =
        sheet_plan::plan_cuts(&result, &options).expect("router plans the overhanging outline");
    assert!(
        plan.sheet_plans[0]
            .steps
            .iter()
            .any(|step| { matches!(step, CutStep2D::LineCut { to_x, .. } if *to_x == width + 1) })
    );
    let input = json!({ "solution": result, "options": options });
    let mut overhang = certificate(
        "cut_plan_2d",
        "legacy router cuts past the physical sheet edge",
        &input,
        &plan,
    );
    overhang["accepted"] = json!(false);
    cases.push(overhang);
}

#[test]
fn planner_certificates() {
    let mut cases = Vec::new();
    saw_schedule_cases(&mut cases);
    reuse_cases(&mut cases);
    legacy_cut_plan_cases(&mut cases);
    // Realistic 4x8 ft kerfed plywood cabinet order (mixed grain, panel-saw guillotine).
    let plywood = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "plywood-4x8".into(),
            width: 2440,
            height: 1220,
            cost: 1.0,
            quantity: None,
            kerf: 3,
            edge_kerf_relief: false,
        }],
        demands: vec![
            RectDemand2D {
                name: "side".into(),
                width: 760,
                height: 580,
                quantity: 4,
                can_rotate: false,
            },
            RectDemand2D {
                name: "shelf".into(),
                width: 820,
                height: 560,
                quantity: 4,
                can_rotate: true,
            },
            RectDemand2D {
                name: "door".into(),
                width: 720,
                height: 410,
                quantity: 4,
                can_rotate: false,
            },
            RectDemand2D {
                name: "drawer".into(),
                width: 520,
                height: 190,
                quantity: 6,
                can_rotate: true,
            },
        ],
    };
    use cut_planning::two_d::saw_plan::{WorkshopOptions, solve_workshop};
    let workshop = WorkshopOptions::default();
    let report = solve_workshop(&plywood, Default::default(), &workshop).expect("cabinet workshop");
    assert_eq!(report.best.solution.sheet_count, 2);
    let saw = cut_planning::two_d::saw_plan::solve_saw(
        &plywood,
        Default::default(),
        &Default::default(),
        &workshop.saw,
    )
    .expect("existing API also retries narrow edge");
    assert_eq!(saw.solution.sheet_count, 2);
    assert!(report.best.plan.counts.cuts <= saw.plan.counts.cuts);
    let result = report.best;
    let options =
        SawPlanOptions2D { batch_across_sheets: result.plan.batch_across_sheets, ..workshop.saw };
    let job = SawJob2D {
        problem: plywood.clone(),
        layouts: result.solution.layouts.iter().map(SawLayout2D::from).collect(),
        stock_indices: result.stock_indices,
        demand_indices: result.demand_indices,
    };
    assert!(result.plan.counts.cuts >= report.pass_lower_bound);
    let physical = certificate(
        "saw_plan",
        "cabinet workshop",
        &json!({"job":job,"options":options}),
        &result.plan,
    );
    reject(&mut cases, &physical, "stale cabinet workpiece", |case| {
        case["solution"]["operations"][0]["workpiece"]["bounds"]["width"] = json!(5);
    });
    if let Some(path) = std::env::var_os("CUT_PLANNING_TRACE") {
        let mut cabinet = physical.clone();
        cabinet["steps"] = json!(report.steps);
        cabinet["stops"] = json!({});
        fs::write(path, serde_json::to_vec(&cabinet).expect("serialize cut trace"))
            .expect("write cut trace");
    }
    cases.push(physical);
    let ply_sol = solve_2d(
        plywood.clone(),
        TwoDOptions { guillotine_required: true, seed: Some(7), ..Default::default() },
    )
    .expect("plywood cabinet guillotine");
    assert!(ply_sol.guillotine && ply_sol.unplaced.is_empty());
    let ply_prices = CutPlanOptions2D {
        preset: CutPlanPreset2D::PanelSaw,
        cut_cost: Some(1.0),
        fence_reset_cost: Some(0.5),
        rotate_cost: Some(2.0),
        tool_up_down_cost: Some(0.25),
        travel_cost: Some(0.125),
    };
    let ply_plan = sheet_plan::plan_cuts(&ply_sol, &ply_prices).expect("plywood panel-saw plan");
    let ply_cut_input = json!({ "solution": ply_sol, "options": ply_prices });
    cases.push(certificate(
        "cut_plan_2d",
        "kerfed plywood cabinet panel-saw cut plan",
        &ply_cut_input,
        &ply_plan,
    ));

    if let Some(path) = std::env::var_os("CUT_PLANNING_PROOFS") {
        let proofs = Path::new(&path);
        let toolchain =
            fs::read_to_string(proofs.join("lean-toolchain")).expect("Lean toolchain pin");
        let json = serde_json::to_vec(&cases).expect("serialize Rust solver output");
        let built = Command::new("elan")
            .current_dir(proofs)
            .args(["run", toolchain.trim(), "lake", "build", "Packing"])
            .status()
            .expect("build Lean proof modules via elan");
        assert!(built.success(), "Lean module build failed");

        let mut checker = Command::new("elan")
            .current_dir(proofs)
            .args(["run", toolchain.trim(), "lake", "env", "lean", "--run", "Check.lean"])
            .stdin(Stdio::piped())
            .spawn()
            .expect("start Lean via elan");
        let sent = checker.stdin.take().expect("Lean input pipe").write_all(&json);
        assert!(checker.wait().expect("wait for Lean").success(), "Lean certificate check failed");
        sent.expect("send Rust solver output to Lean");
    }
}
