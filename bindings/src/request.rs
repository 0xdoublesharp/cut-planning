#![forbid(unsafe_code)]
#[cfg(feature = "one-d")]
use cut_planning::one_d::{OneDProblem, OneDSolution, cut_plan as bars};

#[cfg(feature = "two-d")]
use super::two_d_input::CutSolutionInput;
#[cfg(feature = "optimize")]
use cut_planning::two_d::{
    CandidateOptions2D, TwoDOptions, TwoDProblem,
    cnc::{
        CncOptions, CncSession, solve_cnc_by_sheet_count_with_options, solve_cnc_with_options,
        start_cnc,
    },
    reuse::{InventoryOrder, solve_with_inventory},
    saw_plan::{
        SawTiming, WorkshopOptions, solve_saw, solve_workshop, solve_workshop_by_sheet_count,
    },
    spacing::{Clearance2D, solve_2d_spaced},
};
#[cfg(feature = "two-d")]
use cut_planning::two_d::{
    cnc::{Contour, Machine, MotionProfile, Operation, plan_contours, plan_profiled_route},
    cut_plan as sheets,
    saw_plan::{SawJob2D, SawPlanOptions2D, evaluate_saw_layouts, plan_saw_cuts},
};
#[cfg(feature = "irregular")]
use cut_planning::{
    irregular::{IrregularProblem, IrregularSolution},
    two_d::cnc::{
        IrregularSession, PrecisionOptions, PrecisionSession, plan_irregular,
        plan_irregular_precise, start_irregular, start_irregular_precise,
    },
};
use serde::Deserialize;
use serde_json::to_string;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    #[cfg(feature = "one-d")]
    Bars { problem: OneDProblem, solution: OneDSolution, options: bars::CutPlanOptions1D },
    #[cfg(feature = "two-d")]
    Sheet { solution: CutSolutionInput, options: sheets::CutPlanOptions2D },
    #[cfg(feature = "two-d")]
    Saw { job: SawJob2D, options: SawPlanOptions2D },
    #[cfg(feature = "two-d")]
    Evaluate { job: SawJob2D, options: SawPlanOptions2D },
    #[cfg(feature = "optimize")]
    Workshop { problem: TwoDProblem, options: TwoDOptions, workshop: WorkshopOptions },
    #[cfg(feature = "optimize")]
    WorkshopBySheetCount {
        timing: Option<SawTiming>,
        problem: TwoDProblem,
        options: TwoDOptions,
        workshop: WorkshopOptions,
    },
    #[cfg(feature = "optimize")]
    Inventory { problem: TwoDProblem, inventory: InventoryOrder, workshop: WorkshopOptions },
    #[cfg(feature = "optimize")]
    Spaced { problem: TwoDProblem, gaps: Vec<Clearance2D>, minimum: u32 },
    #[cfg(feature = "two-d")]
    Contours { machine: Machine, contours: Vec<Contour>, profile: MotionProfile },
    #[cfg(feature = "irregular")]
    Nested {
        problem: IrregularProblem,
        solution: IrregularSolution,
        machine: Machine,
        tools: Vec<Vec<usize>>,
        scale: u32,
        profile: MotionProfile,
    },
    #[cfg(feature = "irregular")]
    Precise {
        problem: IrregularProblem,
        solution: IrregularSolution,
        machine: Machine,
        tools: Vec<Vec<usize>>,
        precision: PrecisionOptions,
        profile: MotionProfile,
    },
    #[cfg(feature = "two-d")]
    Route {
        #[serde(default)]
        profile: MotionProfile,
        machine: Machine,
        operations: Vec<Operation>,
    },
    #[cfg(feature = "optimize")]
    SolveSaw {
        problem: TwoDProblem,
        options: TwoDOptions,
        limits: CandidateOptions2D,
        saw: SawPlanOptions2D,
    },
    #[cfg(feature = "optimize")]
    Cnc {
        #[serde(default)]
        by_sheet_count: bool,
        #[serde(default)]
        config: CncOptions,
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
        #[cfg(feature = "one-d")]
        Request::Bars { problem, solution, options } => {
            to_string(&bars::plan_cuts(&problem, &solution, &options)?)?
        }
        #[cfg(feature = "two-d")]
        Request::Sheet { solution, options } => {
            to_string(&sheets::plan_cuts(&solution.into_solution(), &options)?)?
        }
        #[cfg(feature = "two-d")]
        Request::Saw { job, options } => to_string(&plan_saw_cuts(&job, &options)?)?,
        #[cfg(feature = "two-d")]
        Request::Evaluate { job, options } => to_string(&evaluate_saw_layouts(&job, &options)?)?,
        #[cfg(feature = "optimize")]
        Request::WorkshopBySheetCount { problem, options, workshop, timing } => {
            to_string(&solve_workshop_by_sheet_count(&problem, options, &workshop, timing)?)?
        }
        #[cfg(feature = "optimize")]
        Request::Workshop { problem, options, workshop } => {
            to_string(&solve_workshop(&problem, options, &workshop)?)?
        }
        #[cfg(feature = "optimize")]
        Request::Inventory { problem, inventory, workshop } => {
            to_string(&solve_with_inventory(&problem, &inventory, &workshop)?)?
        }
        #[cfg(feature = "optimize")]
        Request::Spaced { problem, gaps, minimum } => {
            to_string(&solve_2d_spaced(&problem, &gaps, minimum)?)?
        }
        #[cfg(feature = "two-d")]
        Request::Contours { machine, contours, profile } => {
            to_string(&plan_contours(&machine, &contours, profile)?)?
        }
        #[cfg(feature = "irregular")]
        Request::Nested { problem, solution, machine, tools, scale, profile } => {
            to_string(&plan_irregular(&problem, &solution, &machine, &tools, scale, profile)?)?
        }
        #[cfg(feature = "irregular")]
        Request::Precise { problem, solution, machine, tools, precision, profile } => to_string(
            &plan_irregular_precise(&problem, &solution, &machine, &tools, precision, profile)?,
        )?,
        #[cfg(feature = "two-d")]
        Request::Route { machine, operations, profile } => {
            to_string(&plan_profiled_route(&machine, &operations, profile)?)?
        }
        #[cfg(feature = "optimize")]
        Request::SolveSaw { problem, options, limits, saw } => {
            to_string(&solve_saw(&problem, options, &limits, &saw)?)?
        }
        #[cfg(feature = "optimize")]
        Request::Cnc {
            problem,
            options,
            limits,
            machine,
            templates,
            profile,
            config,
            by_sheet_count: true,
        } => to_string(&solve_cnc_by_sheet_count_with_options(
            problem, options, &limits, &machine, &templates, profile, config,
        )?)?,
        #[cfg(feature = "optimize")]
        Request::Cnc {
            problem,
            options,
            limits,
            machine,
            templates,
            profile,
            config,
            by_sheet_count: false,
        } => to_string(&solve_cnc_with_options(
            problem, options, &limits, &machine, &templates, profile, config,
        )?)?,
    })
}

/// A cursor owns exactly one planner. No ambient IDs or cross-worker lookup.
#[cfg(any(feature = "optimize", feature = "irregular"))]
pub(super) enum Session {
    #[cfg(feature = "optimize")]
    Cnc(Box<CncSession>),
    #[cfg(feature = "irregular")]
    Nested(Box<IrregularSession>),
    #[cfg(feature = "irregular")]
    Precise(Box<PrecisionSession>),
}

#[cfg(any(feature = "optimize", feature = "irregular"))]
impl Session {
    pub(super) fn open(input: &str) -> Result<(Self, String), Box<dyn std::error::Error>> {
        match serde_json::from_str(input)? {
            #[cfg(feature = "optimize")]
            Request::Cnc {
                problem,
                options,
                limits,
                machine,
                templates,
                profile,
                config,
                by_sheet_count: false,
            } => {
                let session =
                    start_cnc(problem, options, &limits, machine, templates, profile, config)?;
                let summary = to_string(session.summary())?;
                Ok((Self::Cnc(Box::new(session)), summary))
            }
            #[cfg(feature = "irregular")]
            Request::Nested { problem, solution, machine, tools, scale, profile } => {
                let sheet_count = solution.layouts.len();
                let session = start_irregular(problem, solution, machine, tools, scale, profile)?;
                Ok((
                    Self::Nested(Box::new(session)),
                    serde_json::json!({ "sheet_count": sheet_count }).to_string(),
                ))
            }
            #[cfg(feature = "irregular")]
            Request::Precise { problem, solution, machine, tools, precision, profile } => {
                let sheet_count = solution.layouts.len();
                let session =
                    start_irregular_precise(problem, solution, machine, tools, precision, profile)?;
                Ok((
                    Self::Precise(Box::new(session)),
                    serde_json::json!({ "sheet_count": sheet_count }).to_string(),
                ))
            }
            _ => Err("expected a single CNC job or irregular nest".into()),
        }
    }

    pub(super) fn pull(&mut self) -> Result<String, Box<dyn std::error::Error>> {
        Ok(match self {
            #[cfg(feature = "optimize")]
            Self::Cnc(session) => to_string(&session.next_sheet()?)?,
            #[cfg(feature = "irregular")]
            Self::Nested(session) => to_string(&session.next_sheet()?)?,
            #[cfg(feature = "irregular")]
            Self::Precise(session) => to_string(&session.next_sheet()?)?,
        })
    }
}
