//! Shared configuration types and GPU uniform payloads for filter passes.

use acacia_rhi::TextureFormat;

/// Maximum samples per side evaluated by one separable blur pass.
pub const MAX_SEPARABLE_BLUR_TAPS: f32 = 32.0;

/// Gaussian radius multiplier covered by a separable blur pass.
pub const SEPARABLE_BLUR_REACH: f32 = 3.0;

/// Shader variant set name for separable Gaussian blur.
pub const SEPARABLE_BLUR_SHADER: &str = "separable_blur";

/// Shader variant set name for affine color matrix grading/filtering.
pub const COLOR_MATRIX_SHADER: &str = "color_matrix";

/// Shader variant set name for blurred drop-shadow compositing.
pub const SHADOW_SHADER: &str = "shadow";

/// How an optional mask texture modulates a filter pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterMaskMode {
    #[default]
    None,
    Alpha,
    Luminance,
}

impl FilterMaskMode {
    pub const fn shader_code(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Alpha => 1.0,
            Self::Luminance => 2.0,
        }
    }
}

/// Optional GPU texture mask bound during a filter pass.
#[derive(Clone, Copy)]
pub struct FilterMask<'a> {
    pub view: &'a acacia_gpu::api::TextureView,
    pub uv_bounds: [f32; 4],
    pub mode: FilterMaskMode,
}

/// Optional render-graph mask resource reference for [`crate::engine::RhiRenderGraph`] pass helpers.
#[derive(Debug, Clone)]
pub struct FilterMaskResource {
    pub name: String,
    pub uv_bounds: [f32; 4],
    pub mode: FilterMaskMode,
}

/// Render target destination for a filter graph pass.
#[derive(Debug, Clone)]
pub enum FilterTarget {
    /// Transient graph target sized to match `matching`.
    ColorMatching {
        name: String,
        format: TextureFormat,
        matching: String,
    },
    /// Transient graph target at full graph extent.
    Color { name: String, format: TextureFormat },
    /// Pre-declared or imported graph target.
    Existing { name: String, format: TextureFormat },
}

impl FilterTarget {
    pub fn name(&self) -> &str {
        match self {
            Self::ColorMatching { name, .. } | Self::Color { name, .. } | Self::Existing { name, .. } => name,
        }
    }

    pub fn format(&self) -> TextureFormat {
        match self {
            Self::ColorMatching { format, .. } | Self::Color { format, .. } | Self::Existing { format, .. } => *format,
        }
    }
}

/// Source UV bounds, target UV region, and optional hardware viewport/scissor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterRegion {
    pub source_uv: [f32; 4],
    pub target_uv: [f32; 4],
    pub viewport: Option<[f32; 4]>,
    pub scissor: Option<[u32; 4]>,
}

impl Default for FilterRegion {
    fn default() -> Self {
        Self::full()
    }
}

impl FilterRegion {
    /// Covers the entire normalized `[0, 1]` source and target textures.
    #[must_use]
    pub const fn full() -> Self {
        Self {
            source_uv: [0.0, 0.0, 1.0, 1.0],
            target_uv: [0.0, 0.0, 1.0, 1.0],
            viewport: None,
            scissor: None,
        }
    }

    /// Covers `content` pixels anchored at `[0, 0]` inside a `surface`-sized texture.
    #[must_use]
    pub fn sub_surface(content: (u32, u32), surface: (u32, u32)) -> Self {
        let uv = [
            0.0,
            0.0,
            content.0 as f32 / surface.0.max(1) as f32,
            content.1 as f32 / surface.1.max(1) as f32,
        ];
        Self {
            source_uv: uv,
            target_uv: uv,
            viewport: None,
            scissor: None,
        }
    }

    /// Maps an arbitrary source UV rect onto a destination pixel rect within `target_size`.
    #[must_use]
    pub fn pixel_rect(rect: [u32; 4], target_size: [u32; 2], source_uv: [f32; 4]) -> Self {
        let w = target_size[0].max(1) as f32;
        let h = target_size[1].max(1) as f32;
        let target_uv = [
            rect[0] as f32 / w,
            rect[1] as f32 / h,
            (rect[0] + rect[2]) as f32 / w,
            (rect[1] + rect[3]) as f32 / h,
        ];
        Self {
            source_uv,
            target_uv,
            viewport: None,
            scissor: Some(rect),
        }
    }

    /// Sets an explicit hardware viewport `[x, y, width, height]`.
    #[must_use]
    pub const fn with_viewport(mut self, viewport: [f32; 4]) -> Self {
        self.viewport = Some(viewport);
        self
    }

    /// Sets an explicit hardware scissor rectangle `[x, y, width, height]`.
    #[must_use]
    pub const fn with_scissor(mut self, scissor: [u32; 4]) -> Self {
        self.scissor = Some(scissor);
        self
    }
}

/// Direction of one pass of a separable blur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlurAxis {
    Horizontal,
    Vertical,
}

/// Boundary behavior for samples outside `FilterRegion::source_uv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlurBorderMode {
    /// Clamps sample coordinates to `source_uv` (fullscreen HDR post passes).
    #[default]
    Clamp,
    /// Treats out-of-bounds samples as transparent zero (UI layer padding).
    TransparentZero,
}

/// Parameters for one pass of [`SEPARABLE_BLUR_SHADER`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeparableBlurSpec {
    pub axis: BlurAxis,
    pub surface_size: (u32, u32),
    pub sigma: f32,
    pub max_taps: f32,
    pub reach: f32,
    pub border: BlurBorderMode,
    pub force_opaque_alpha: bool,
    pub region: FilterRegion,
}

impl SeparableBlurSpec {
    /// Standard Gaussian blur with bounded taps along `axis`.
    #[must_use]
    pub fn gaussian(axis: BlurAxis, surface_size: (u32, u32), sigma: f32) -> Self {
        Self {
            axis,
            surface_size,
            sigma: sigma.max(0.0),
            max_taps: MAX_SEPARABLE_BLUR_TAPS,
            reach: SEPARABLE_BLUR_REACH,
            border: BlurBorderMode::Clamp,
            force_opaque_alpha: false,
            region: FilterRegion::full(),
        }
    }

    /// Separable Gaussian blur configured for padded UI layer surfaces.
    #[must_use]
    pub fn ui_layer(axis: BlurAxis, content: (u32, u32), surface: (u32, u32), sigma: f32) -> Self {
        Self {
            border: BlurBorderMode::TransparentZero,
            region: FilterRegion::sub_surface(content, surface),
            ..Self::gaussian(axis, surface, sigma)
        }
    }

    /// Separable Gaussian blur replacing HDR bloom's half-res filter loop.
    #[must_use]
    pub fn bloom(axis: BlurAxis, half_res: (u32, u32), max_iterations: u32, scatter: f32) -> Self {
        let clamped_radius = max_iterations.clamp(1, 8) as f32;
        let sigma = (0.73 + 0.34 * (clamped_radius - 1.0)) * (0.6 + 0.4 * scatter.clamp(0.0, 1.0));
        Self {
            force_opaque_alpha: true,
            border: BlurBorderMode::Clamp,
            ..Self::gaussian(axis, half_res, sigma)
        }
    }

    /// Packs these parameters into the GPU uniform layout.
    #[must_use]
    pub fn to_uniform(&self, mask_uv: [f32; 4], mask_mode: FilterMaskMode) -> SeparableBlurUniform {
        let sigma = self.sigma.max(0.0);
        let (du, dv, adjusted_sigma, taps) = if sigma <= 0.0 {
            (0.0, 0.0, 0.0001, 0.0)
        } else {
            let max_taps = self.max_taps.max(1.0);
            let reach = (self.reach.max(0.5) * sigma).ceil().max(1.0);
            let spacing = (reach / max_taps).ceil().max(1.0);
            let taps = (reach / spacing).ceil().max(1.0);
            let extent = match self.axis {
                BlurAxis::Horizontal => self.surface_size.0,
                BlurAxis::Vertical => self.surface_size.1,
            }
            .max(1) as f32;
            let step = spacing / extent;
            let (du, dv) = match self.axis {
                BlurAxis::Horizontal => (step, 0.0),
                BlurAxis::Vertical => (0.0, step),
            };
            (du, dv, sigma / spacing, taps)
        };
        SeparableBlurUniform {
            source_uv: self.region.source_uv,
            target_uv: self.region.target_uv,
            mask_uv,
            blur: [du, dv, adjusted_sigma, taps],
            flags: [
                if self.border == BlurBorderMode::TransparentZero {
                    1.0
                } else {
                    0.0
                },
                mask_mode.shader_code(),
                if self.force_opaque_alpha { 1.0 } else { 0.0 },
                0.0,
            ],
        }
    }
}

/// Alpha and clamping domain for [`COLOR_MATRIX_SHADER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorMatrixAlphaMode {
    /// Unpremultiply, apply matrix, clamp `[0, 1]`, scale alpha, re-premultiply.
    #[default]
    PremultipliedClamp,
    /// Clamp negative channels to `0`, apply matrix + saturation, keep alpha.
    HdrStraight,
}

/// Parameters for [`COLOR_MATRIX_SHADER`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorMatrixSpec {
    pub rows: [[f32; 4]; 3],
    pub alpha_scale: f32,
    pub saturation: f32,
    pub alpha_mode: ColorMatrixAlphaMode,
    pub region: FilterRegion,
}

impl ColorMatrixSpec {
    /// Premultiplied UI color matrix pass with explicit `region`.
    #[must_use]
    pub fn ui_layer(rows: [[f32; 4]; 3], alpha_scale: f32, region: FilterRegion) -> Self {
        Self {
            rows,
            alpha_scale,
            saturation: 1.0,
            alpha_mode: ColorMatrixAlphaMode::PremultipliedClamp,
            region,
        }
    }

    /// HDR color grading pass matching `exp2(post_exposure)`, temperature/tint,
    /// contrast around a `0.18` pivot, and Rec.709 luminance saturation.
    #[must_use]
    pub fn color_grading(post_exposure: f32, temperature: f32, tint: f32, contrast: f32, saturation: f32) -> Self {
        let exposure = 2.0_f32.powf(post_exposure.clamp(-10.0, 10.0));
        let contrast = contrast.clamp(0.0, 4.0);
        let saturation = saturation.clamp(0.0, 4.0);
        let temp = temperature.clamp(-1.0, 1.0);
        let tint = tint.clamp(-1.0, 1.0);
        let balance_r = (1.0 + temp * 0.12).max(0.0);
        let balance_g = (1.0 + tint * 0.08).max(0.0);
        let balance_b = (1.0 - temp * 0.12).max(0.0);
        let bias = 0.18 * (1.0 - contrast);
        Self {
            rows: [
                [exposure * balance_r * contrast, 0.0, 0.0, bias],
                [0.0, exposure * balance_g * contrast, 0.0, bias],
                [0.0, 0.0, exposure * balance_b * contrast, bias],
            ],
            alpha_scale: 1.0,
            saturation,
            alpha_mode: ColorMatrixAlphaMode::HdrStraight,
            region: FilterRegion::full(),
        }
    }

    /// Packs these parameters into the GPU uniform layout.
    #[must_use]
    pub fn to_uniform(&self, mask_uv: [f32; 4], mask_mode: FilterMaskMode) -> ColorMatrixUniform {
        ColorMatrixUniform {
            source_uv: self.region.source_uv,
            target_uv: self.region.target_uv,
            mask_uv,
            color_r: self.rows[0],
            color_g: self.rows[1],
            color_b: self.rows[2],
            controls: [
                self.alpha_scale,
                self.saturation,
                mask_mode.shader_code(),
                if self.alpha_mode == ColorMatrixAlphaMode::HdrStraight {
                    1.0
                } else {
                    0.0
                },
            ],
            upscale: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

/// The `controls.w` code of the output mode of [`COLOR_MATRIX_SHADER`].
const COLOR_MATRIX_OUTPUT_MODE: f32 = 2.0;

/// The output stage's pass of [`COLOR_MATRIX_SHADER`] over a whole finished
/// frame: its color, as the display shows it, through `rows` in linear RGB,
/// kept at or above zero and raised to `exponent`, with alpha kept. A frame
/// that holds its color sRGB-encoded, in a format without an sRGB view, is
/// decoded before the matrix and encoded after the power.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColorMatrixOutput {
    pub(crate) rows: [[f32; 4]; 3],
    pub(crate) exponent: f32,
    pub(crate) encoded: bool,
}

impl ColorMatrixOutput {
    /// Packs these parameters into the GPU uniform layout.
    pub(crate) fn to_uniform(self) -> ColorMatrixUniform {
        let full = FilterRegion::full();
        ColorMatrixUniform {
            source_uv: full.source_uv,
            target_uv: full.target_uv,
            mask_uv: full.source_uv,
            color_r: self.rows[0],
            color_g: self.rows[1],
            color_b: self.rows[2],
            controls: [
                self.exponent,
                if self.encoded { 1.0 } else { 0.0 },
                FilterMaskMode::None.shader_code(),
                COLOR_MATRIX_OUTPUT_MODE,
            ],
            upscale: [1.0, 1.0, 0.0, 0.0],
        }
    }
}

/// Parameters for [`SHADOW_SHADER`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowSpec {
    pub offset_uv: [f32; 2],
    pub premultiplied_color: [f32; 4],
    pub shadow_only: bool,
    pub region: FilterRegion,
}

impl ShadowSpec {
    /// Drop shadow composited beneath the pre-blur foreground over a UI surface.
    #[must_use]
    pub fn ui_layer(content: (u32, u32), surface: (u32, u32), offset_px: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            offset_uv: [
                offset_px[0] / surface.0.max(1) as f32,
                offset_px[1] / surface.1.max(1) as f32,
            ],
            premultiplied_color: [color[0] * color[3], color[1] * color[3], color[2] * color[3], color[3]],
            shadow_only: false,
            region: FilterRegion::sub_surface(content, surface),
        }
    }

    /// Packs these parameters into the GPU uniform layout.
    #[must_use]
    pub fn to_uniform(&self, mask_uv: [f32; 4], mask_mode: FilterMaskMode) -> ShadowUniform {
        ShadowUniform {
            source_uv: self.region.source_uv,
            target_uv: self.region.target_uv,
            mask_uv,
            color: self.premultiplied_color,
            controls: [
                self.offset_uv[0],
                self.offset_uv[1],
                mask_mode.shader_code(),
                if self.shadow_only { 1.0 } else { 0.0 },
            ],
        }
    }
}

/// GPU uniform struct matching `SeparableBlurParams` in `separable_blur.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SeparableBlurUniform {
    pub source_uv: [f32; 4],
    pub target_uv: [f32; 4],
    pub mask_uv: [f32; 4],
    pub blur: [f32; 4],
    pub flags: [f32; 4],
}

/// GPU uniform struct matching `ColorMatrixParams` in `color_matrix.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ColorMatrixUniform {
    pub source_uv: [f32; 4],
    pub target_uv: [f32; 4],
    pub mask_uv: [f32; 4],
    pub color_r: [f32; 4],
    pub color_g: [f32; 4],
    pub color_b: [f32; 4],
    pub controls: [f32; 4],
    pub upscale: [f32; 4],
}

/// GPU uniform struct matching `ShadowParams` in `shadow.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowUniform {
    pub source_uv: [f32; 4],
    pub target_uv: [f32; 4],
    pub mask_uv: [f32; 4],
    pub color: [f32; 4],
    pub controls: [f32; 4],
}
