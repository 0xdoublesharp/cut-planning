use std::{error::Error, time::Instant};

use cut_planning::two_d::saw_plan::{
    SawJob2D, SawLayout2D, SawPlanOptions2D, SawSearchLimits2D, plan_saw_cuts,
};
use cut_planning::two_d::*;
use serde::Serialize;
use serde_json::{Value, json};

fn measure<T: Serialize, E: Error + 'static>(
    case: &str,
    variant: &str,
    input: Value,
    samples: usize,
    mut solve: impl FnMut() -> Result<T, E>,
) -> Result<Value, Box<dyn Error>> {
    let mut result = solve()?;
    let mut times = Vec::with_capacity(samples);
    for _ in 0..samples {
        let started = Instant::now();
        result = solve()?;
        times.push(started.elapsed().as_nanos());
        std::hint::black_box(&result);
    }
    times.sort_unstable();
    let median = times.get(samples / 2).copied().ok_or("empty timing sample")?;
    let p95 = times.get(samples.saturating_mul(95) / 100).copied().ok_or("missing percentile")?;
    Ok(json!({"case": case, "variant": variant, "input": input, "samples": samples,
        "median_us": median as f64 / 1000.0, "p95_us": p95 as f64 / 1000.0,
        "output": result}))
}

fn saw_job() -> SawJob2D {
    SawJob2D {
        problem: TwoDProblem {
            sheets: vec![Sheet2D {
                name: "stock".into(),
                width: 1209,
                height: 600,
                cost: 1.0,
                quantity: None,
                kerf: 3,
                edge_kerf_relief: false,
            }],
            demands: vec![RectDemand2D {
                name: "panel".into(),
                width: 300,
                height: 600,
                quantity: 12,
                can_rotate: false,
            }],
        },
        layouts: (0..3)
            .map(|_| SawLayout2D {
                width: 1209,
                height: 600,
                placements: (0..4)
                    .map(|i| Placement2D {
                        name: "panel".into(),
                        x: i * 303,
                        y: 0,
                        width: 300,
                        height: 600,
                        rotated: false,
                    })
                    .collect(),
            })
            .collect(),
        stock_indices: vec![0; 3],
        demand_indices: vec![vec![0; 4]; 3],
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut rows = Vec::new();
    let job = saw_job();
    for batching in [false, true] {
        let options = SawPlanOptions2D {
            batch_across_sheets: batching,
            search: SawSearchLimits2D {
                max_states: 100_000,
                beam_width: 256,
                ..SawSearchLimits2D::default()
            },
            ..SawPlanOptions2D::default()
        };
        rows.push(measure(
            if batching { "saw-batched" } else { "saw-sequential" },
            "ordinary",
            json!({"job": &job, "options": &options}),
            11,
            || plan_saw_cuts(&job, &options),
        )?);
    }
    let mut single_job = job.clone();
    single_job.layouts.truncate(1);
    single_job.stock_indices.truncate(1);
    single_job.demand_indices.truncate(1);
    single_job.problem.demands[0].quantity = 4;
    let single_options = SawPlanOptions2D {
        search: SawSearchLimits2D {
            max_states: 100_000,
            beam_width: 256,
            ..SawSearchLimits2D::default()
        },
        ..SawPlanOptions2D::default()
    };
    rows.push(measure(
        "saw-single",
        "ordinary",
        json!({"job": &single_job, "options": &single_options}),
        31,
        || plan_saw_cuts(&single_job, &single_options),
    )?);
    let reuse = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "sheet".into(),
            width: 24,
            height: 20,
            cost: 4.0,
            quantity: Some(3),
            kerf: 0,
            edge_kerf_relief: false,
        }],
        demands: [(6, 4), (14, 10), (10, 6), (6, 12)]
            .into_iter()
            .enumerate()
            .map(|(i, (width, height))| RectDemand2D {
                name: i.to_string(),
                width,
                height,
                quantity: 1,
                can_rotate: true,
            })
            .collect(),
    };
    let reuse_options = TwoDOptions {
        algorithm: TwoDAlgorithm::MaxRectsBottomLeft,
        seed: Some(7),
        multistart_runs: 1,
        ..TwoDOptions::default()
    };
    rows.push(measure(
        "forecast-reuse",
        "ordinary",
        json!({"problem": &reuse, "options": &reuse_options}),
        31,
        || solve_2d(reuse.clone(), reuse_options.clone()),
    )?);

    let forecast = cut_planning::two_d::reuse::ReuseForecast2D {
        demands: vec![cut_planning::two_d::reuse::ForecastPart2D {
            width: 8,
            height: 7,
            quantity: 4,
            can_rotate: false,
            weight: 1.0,
        }],
    };
    let reuse_search = cut_planning::two_d::reuse::ReuseOptions2D {
        max_candidate_solves: 8,
        ..Default::default()
    };
    rows.push(measure("forecast-reuse", "forecast", json!({"problem": &reuse, "options": &reuse_options, "forecast": &forecast, "reuse_options": &reuse_search}), 21,
        || cut_planning::two_d::reuse::solve_2d_with_reuse(reuse.clone(), reuse_options.clone(), &forecast, &reuse_search))?);

    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}
