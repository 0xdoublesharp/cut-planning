#![cfg(feature = "two-d")]

use cut_planning::two_d::saw_plan::{SawJob2D, SawLayout2D, plan_saw_cuts};
use cut_planning::two_d::{
    RectDemand2D, Sheet2D, TwoDAlgorithm, TwoDOptions, TwoDProblem, solve_2d,
};

fn problem(types: usize, width: u32, height: u32) -> TwoDProblem {
    TwoDProblem {
        sheets: vec![Sheet2D {
            name: "stock".into(),
            width,
            height,
            cost: 1.0,
            quantity: Some(types),
            kerf: 0,
            edge_kerf_relief: false,
        }],
        demands: (0..types)
            .map(|i| RectDemand2D {
                name: format!("part_{i}"),
                width: 1,
                height: 2,
                quantity: 1,
                can_rotate: true,
            })
            .collect(),
    }
}

#[test]
fn assigned_rotations_keep_source_dimensions_and_feed_saw_planner() {
    let input = problem(1, 2, 1);
    for threshold in [0, 8] {
        let solution = solve_2d(
            input.clone(),
            TwoDOptions {
                algorithm: TwoDAlgorithm::RotationSearch,
                seed: Some(42),
                multistart_runs: 16,
                auto_rotation_search_max_types: threshold,
                ..Default::default()
            },
        )
        .expect("rotation search");
        assert!(solution.unplaced.is_empty());
        let part = &solution.layouts[0].placements[0];
        assert_eq!((part.width, part.height, part.rotated), (2, 1, true));
        let job = SawJob2D {
            problem: input.clone(),
            layouts: solution.layouts.iter().map(SawLayout2D::from).collect(),
            stock_indices: vec![0],
            demand_indices: vec![vec![0]],
        };
        assert!(plan_saw_cuts(&job, &Default::default()).is_ok());
    }
}
