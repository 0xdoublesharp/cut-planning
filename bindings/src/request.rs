#![forbid(unsafe_code)]
use super::two_d_input;

use cut_planning::{
    irregular::{IrregularProblem, IrregularSolution},
    one_d::{OneDProblem, OneDSolution, cut_plan as bars},
    two_d::{
        CandidateOptions2D, TwoDOptions, TwoDProblem,
        cnc::{
            Contour, Machine, MotionProfile, Operation, plan_contours, plan_irregular,
            plan_profiled_route, solve_cnc_by_sheet_count, solve_cnc_profiled,
        },
        cut_plan as sheets,
        reuse::{InventoryOrder, solve_with_inventory},
        saw_plan::{
            SawJob2D, SawPlanOptions2D, SawTiming, WorkshopOptions, evaluate_saw_layouts,
            plan_saw_cuts, solve_saw, solve_workshop, solve_workshop_by_sheet_count,
        },
        spacing::{Clearance2D, solve_2d_spaced},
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
    Workshop {
        problem: TwoDProblem,
        options: TwoDOptions,
        workshop: WorkshopOptions,
    },
    WorkshopBySheetCount {
        timing: Option<SawTiming>,
        problem: TwoDProblem,
        options: TwoDOptions,
        workshop: WorkshopOptions,
    },
    Inventory {
        problem: TwoDProblem,
        inventory: InventoryOrder,
        workshop: WorkshopOptions,
    },
    Spaced {
        problem: TwoDProblem,
        gaps: Vec<Clearance2D>,
        minimum: u32,
    },
    Contours {
        machine: Machine,
        contours: Vec<Contour>,
        profile: MotionProfile,
    },
    Nested {
        problem: IrregularProblem,
        solution: IrregularSolution,
        machine: Machine,
        tools: Vec<Vec<usize>>,
        scale: u32,
        profile: MotionProfile,
    },
    Route {
        #[serde(default)]
        profile: MotionProfile,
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
        #[serde(default)]
        by_sheet_count: bool,
        profile: Option<MotionProfile>,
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
        Request::WorkshopBySheetCount { problem, options, workshop, timing } => {
            to_string(&solve_workshop_by_sheet_count(&problem, options, &workshop, timing)?)?
        }
        Request::Workshop { problem, options, workshop } => {
            to_string(&solve_workshop(&problem, options, &workshop)?)?
        }
        Request::Inventory { problem, inventory, workshop } => {
            to_string(&solve_with_inventory(&problem, &inventory, &workshop)?)?
        }
        Request::Spaced { problem, gaps, minimum } => {
            to_string(&solve_2d_spaced(&problem, &gaps, minimum)?)?
        }
        Request::Contours { machine, contours, profile } => {
            to_string(&plan_contours(&machine, &contours, profile)?)?
        }
        Request::Nested { problem, solution, machine, tools, scale, profile } => {
            to_string(&plan_irregular(&problem, &solution, &machine, &tools, scale, profile)?)?
        }
        Request::Route { machine, operations, profile } => {
            to_string(&plan_profiled_route(&machine, &operations, profile)?)?
        }
        Request::SolveSaw { problem, options, limits, saw } => {
            to_string(&solve_saw(&problem, options, &limits, &saw)?)?
        }
        Request::Cnc {
            problem,
            options,
            limits,
            machine,
            templates,
            profile,
            by_sheet_count: true,
        } => to_string(&solve_cnc_by_sheet_count(
            problem, options, &limits, &machine, &templates, profile,
        )?)?,
        Request::Cnc {
            problem,
            options,
            limits,
            machine,
            templates,
            profile,
            by_sheet_count: false,
        } => to_string(&solve_cnc_profiled(
            problem, options, &limits, &machine, &templates, profile,
        )?)?,
    })
}
