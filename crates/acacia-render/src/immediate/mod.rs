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

/// The fixed formats the immediate and outline passes attach beside the
/// frame's depth.
pub(crate) const MULTISAMPLED_TARGETS: [acacia_rhi::TextureFormat; 2] =
    [crate::reactive::REACTIVE_FORMAT, outline::MASK_FORMAT];

#[cfg(test)]
#[path = "../tests/immediate/mod.rs"]
mod tests;
