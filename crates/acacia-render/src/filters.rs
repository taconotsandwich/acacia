//! Shared GPU image-space filter kernels (`separable_blur`, `color_matrix`, `shadow`).

mod gpu;
mod types;

pub use gpu::{
    FilterGpu, FilterGpuCell, FilterKind, FilterUniformSlot, FilterUniforms, add_color_matrix_pass,
    add_separable_blur_pass, add_shadow_pass, prepare_filter_gpu, record_color_matrix, record_separable_blur,
    record_shadow,
};
pub use types::{
    BlurAxis, BlurBorderMode, COLOR_MATRIX_SHADER, ColorMatrixAlphaMode, ColorMatrixSpec, ColorMatrixUniform,
    FilterMask, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget, MAX_SEPARABLE_BLUR_TAPS,
    SEPARABLE_BLUR_REACH, SEPARABLE_BLUR_SHADER, SHADOW_SHADER, SeparableBlurSpec, SeparableBlurUniform, ShadowSpec,
    ShadowUniform,
};

#[cfg(test)]
#[path = "tests/filters/mod.rs"]
mod tests;
