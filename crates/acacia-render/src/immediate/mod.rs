mod feature;
mod gpu;
mod outline;
mod systems;

pub(crate) use feature::IMMEDIATE_OVERLAY_FEATURE_ID;
pub use feature::{AcaciaImmediateDepthFeature, AcaciaImmediateOverlayFeature};
pub use gpu::ImmediateDrawGpu;
pub use outline::{
    AcaciaSelectionOutlineFeature, OutlineKind, OutlineShape, OutlineStyle, SelectionOutline, SelectionOutlineGpu,
    prepare_selection_outline_gpu,
};
pub use systems::prepare_immediate_draw_gpu;

#[cfg(test)]
#[path = "../tests/immediate/mod.rs"]
mod tests;
