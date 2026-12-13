#![forbid(unsafe_code)]
use super::two_d_input;

use cut_planning::{
    one_d::{OneDProblem, OneDSolution, cut_plan as bars},
    two_d::{
        CandidateOptions2D, TwoDOptions, TwoDProblem,
        cnc::{Machine, Operation, plan_route, solve_cnc},
        cut_plan as sheets,
        saw_plan::{SawJob2D, SawPlanOptions2D, evaluate_saw_layouts, plan_saw_cuts, solve_saw},
    },
};
use serde::Deserialize;
use serde_json::to_string;
use two_d_input::CutSolutionInput;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Bars {
        problem: OneDProblem,
        solution: OneDSolution,
        options: bars::CutPlanOptions1D,
    },
    Sheet {
        solution: CutSolutionInput,
        options: sheets::CutPlanOptions2D,
    },
    Saw {
        job: SawJob2D,
        options: SawPlanOptions2D,
    },
    Evaluate {
        job: SawJob2D,
        options: SawPlanOptions2D,
    },
    Route {
        machine: Machine,
        operations: Vec<Operation>,
    },
    SolveSaw {
        problem: TwoDProblem,
        options: TwoDOptions,
        limits: CandidateOptions2D,
        saw: SawPlanOptions2D,
    },
    Cnc {
        problem: TwoDProblem,
        options: TwoDOptions,
        limits: CandidateOptions2D,
        machine: Machine,
        templates: Vec<Vec<Operation>>,
    },
}

pub(super) fn dispatch(input: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(match serde_json::from_str(input)? {
        Request::Bars { problem, solution, options } => {
            to_string(&bars::plan_cuts(&problem, &solution, &options)?)?
        }
        Request::Sheet { solution, options } => {
            to_string(&sheets::plan_cuts(&solution.into_solution(), &options)?)?
        }
        Request::Saw { job, options } => to_string(&plan_saw_cuts(&job, &options)?)?,
        Request::Evaluate { job, options } => to_string(&evaluate_saw_layouts(&job, &options)?)?,
        Request::Route { machine, operations } => to_string(&plan_route(&machine, &operations)?)?,
        Request::SolveSaw { problem, options, limits, saw } => {
            to_string(&solve_saw(&problem, options, &limits, &saw)?)?
        }
        Request::Cnc { problem, options, limits, machine, templates } => {
            to_string(&solve_cnc(problem, options, &limits, &machine, &templates)?)?
        }
    })
}
