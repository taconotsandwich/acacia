//! Shared GPU image-space filter kernels (`separable_blur`, `color_matrix`, `shadow`).

mod gpu;
mod passes;
mod types;

pub use gpu::{
    FilterGpu, FilterGpuCell, FilterGpuError, FilterKind, FilterUniformSlot, FilterUniforms, prepare_filter_gpu,
};
pub(crate) use passes::record_color_matrix_output;
pub use passes::{
    add_color_matrix_pass, add_color_matrix_pass_with_blend, add_separable_blur_pass, add_shadow_pass,
    add_upscale_pass_with_blend, record_color_matrix, record_color_matrix_with_blend, record_separable_blur,
    record_shadow, record_upscale_with_blend,
};
pub(crate) use types::ColorMatrixOutput;
pub use types::{
    BlurAxis, BlurBorderMode, COLOR_MATRIX_SHADER, ColorMatrixAlphaMode, ColorMatrixSpec, ColorMatrixUniform,
    FilterMask, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget, MAX_SEPARABLE_BLUR_TAPS,
    SEPARABLE_BLUR_REACH, SEPARABLE_BLUR_SHADER, SHADOW_SHADER, SeparableBlurSpec, SeparableBlurUniform, ShadowSpec,
    ShadowUniform,
};

#[cfg(test)]
#[path = "tests/filters/mod.rs"]
mod tests;
