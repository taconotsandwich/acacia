//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod cost;
pub mod dsp;
pub mod time_pitch;

mod curve;

pub use cost::CpuCost;
pub use curve::CurveShape;
pub use dsp::config::parameters::DspEffectConfigInternal;
pub use dsp::parameter::prepared::PreparedDspValueInternal;
pub use dsp::sidechain::DspSidechainInternal;
pub use dsp::{
    DspEffect, DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspSidechain,
    DspSnapshotError, DspValue, PreparedDspValue,
};

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
