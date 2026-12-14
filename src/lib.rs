#![cfg_attr(feature = "two-d", doc = include_str!("../docs/rust.md"))]
#![cfg_attr(
    not(feature = "two-d"),
    doc = "Turn packed stock into ordered cutting operations using Bin Packing's layout types."
)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]

pub mod cut_plan;
pub use bin_packing::{BinPackingError, Result, optimization};
pub use cut_plan::CutPlanError;

#[cfg(feature = "one-d")]
/// Linear stock and chop saw sequencing.
pub mod one_d {
    pub use bin_packing::one_d::*;
    pub mod cut_plan;
}

#[cfg(feature = "two-d")]
/// Rectangular stock, saw schedules, offcut reuse and CNC routing.
pub mod two_d {
    pub use bin_packing::two_d::*;
    pub mod cnc;
    pub mod cut_plan;
    pub mod reuse;
    pub mod saw_plan;

    #[derive(Clone, Copy)]
    enum Selection {
        Overall,
        BySheetCount,
    }

    impl Selection {
        fn group(self, sheets: usize) -> usize {
            match self {
                Self::Overall => 0,
                Self::BySheetCount => sheets,
            }
        }

        fn limits(self, limits: &CandidateOptions2D) -> CandidateOptions2D {
            let mut allowed = limits.clone();
            // The ordinary shortlist inherits the baseline's material use.
            // Comparisons must also be able to show the cost of an extra sheet.
            if matches!(self, Self::BySheetCount) {
                allowed.max_sheet_count.get_or_insert(usize::MAX);
                allowed.max_material_cost.get_or_insert(f64::MAX);
                allowed.max_waste_area.get_or_insert(u64::MAX);
            }
            allowed
        }
    }
}

#[cfg(feature = "irregular")]
pub use bin_packing::irregular;
#[cfg(feature = "three-d")]
pub use bin_packing::three_d;
