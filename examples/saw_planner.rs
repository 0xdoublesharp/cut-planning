//! Run with `cargo run -p cut-planning --example saw_planner`.
use cut_planning::two_d::saw_plan::{SawJob2D, SawPlanOptions2D, plan_saw_cuts};
use cut_planning::two_d::{
    RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem, solve_2d_indexed,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let problem = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "plywood".into(),
            width: 1209,
            height: 600,
            cost: 1.0,
            quantity: Some(1),
            kerf: 3,
            edge_kerf_relief: false,
        }],
        demands: vec![RectDemand2D {
            name: "panel".into(),
            width: 300,
            height: 600,
            quantity: 4,
            can_rotate: false,
        }],
    };
    let indexed = solve_2d_indexed(
        &problem,
        TwoDOptions { algorithm: TwoDAlgorithm::Guillotine, ..Default::default() },
    )?;
    let job = SawJob2D::from_indexed(&problem, &indexed);
    let plan = plan_saw_cuts(&job, &SawPlanOptions2D::default())?;
    println!("{}", serde_json::to_string_pretty(&plan)?);
    Ok(())
}
