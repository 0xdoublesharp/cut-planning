//! Turn packed stock into ordered cutting operations.
//!
//! The packing types here are re-exports of the solver's own types, so
//! layouts can cross the crate boundary without serialization or conversion.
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
}

#[cfg(feature = "irregular")]
pub use bin_packing::irregular;
#[cfg(feature = "three-d")]
pub use bin_packing::three_d;
