//! The pipelines a layer is composited through, one set per blend.
//!
//! Most blend modes need the colour beneath the layer inside the shader, which
//! reads it from a copy of that backdrop and lays the result down with OVER,
//! like a layer that does not blend at all. Five need no copy: multiply,
//! screen, plus-lighter, darken and lighten are each one blend state, so the
//! GPU's own blending does the work against whatever is already in the target.

use acacia_gpu::api::{BlendComponent, BlendFactor, BlendOperation, BlendState};
use acacia_gpu::{GpuDevice, GpuError};

use crate::layer::UiBlendMode;

/// One blend's composite, in each kind of pass a layer is composited in.
pub struct UiCompositeFlavours {
    /// Into a parent layer's surface, reapplying through the stencil the
    /// clips the layer inherits.
    pub stencil: acacia_gpu::api::RenderPipeline,
    /// Onto a target with no depth attachment.
    pub plain: acacia_gpu::api::RenderPipeline,
    /// Onto a target with a depth attachment, tested against it.
    pub depth: acacia_gpu::api::RenderPipeline,
    /// Onto a target with a depth attachment, drawn whatever it holds.
    pub depth_always: acacia_gpu::api::RenderPipeline,
}

pub struct UiCompositePipelines {
    over: UiCompositeFlavours,
    multiply: UiCompositeFlavours,
    screen: UiCompositeFlavours,
    plus_lighter: UiCompositeFlavours,
    darken: UiCompositeFlavours,
    lighten: UiCompositeFlavours,
}

/// Colour as it lands under OVER, which every blend's alpha follows but one.
const OVER: BlendComponent = BlendComponent::OVER;

/// A colour component that takes both sides whole: what `min` and `max` need,
/// since they ignore their factors and the API requires them to be one.
const fn both(operation: BlendOperation) -> BlendComponent {
    BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation,
    }
}

impl UiCompositePipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::PipelineLayout,
        module: &acacia_gpu::api::ShaderModule,
        format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, GpuError> {
        let flavours = |name: &str, blend: BlendState| {
            let pipeline = |flavour: &str, depth| {
                super::create_composite_pipeline(
                    gpu,
                    &format!("ui_composite_{name}{flavour}"),
                    layout,
                    module,
                    ("vs_main", "fs_main"),
                    format,
                    Some(blend),
                    depth,
                )
            };
            let depth = |compare| Some(super::depth_state(depth_format, compare));
            Ok::<_, GpuError>(UiCompositeFlavours {
                stencil: pipeline("_stencil", Some(super::stencil::test_state()))?,
                plain: pipeline("", None)?,
                depth: pipeline("_depth", depth(acacia_gpu::api::CompareFunction::LessEqual))?,
                depth_always: pipeline(
                    "_depth_always",
                    depth(acacia_gpu::api::CompareFunction::Always),
                )?,
            })
        };
        Ok(Self {
            over: flavours("over", BlendState::PREMULTIPLIED_ALPHA_BLENDING)?,
            // Cs x Cb, plus the backdrop where the layer leaves it uncovered.
            multiply: flavours(
                "multiply",
                BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Dst,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                    alpha: OVER,
                },
            )?,
            // Cs + Cb - Cs x Cb.
            screen: flavours(
                "screen",
                BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrc,
                        operation: BlendOperation::Add,
                    },
                    alpha: OVER,
                },
            )?,
            // Colour and coverage both summed, and clamped by the target.
            plus_lighter: flavours(
                "plus_lighter",
                BlendState {
                    color: both(BlendOperation::Add),
                    alpha: both(BlendOperation::Add),
                },
            )?,
            // The shader lays the layer over white first, so that where it
            // leaves the backdrop uncovered the minimum is the backdrop.
            darken: flavours(
                "darken",
                BlendState {
                    color: both(BlendOperation::Min),
                    alpha: OVER,
                },
            )?,
            lighten: flavours(
                "lighten",
                BlendState {
                    color: both(BlendOperation::Max),
                    alpha: OVER,
                },
            )?,
        })
    }

    /// What a layer blended by `mode` is composited through.
    ///
    /// Every mode the shader blends itself is laid down with OVER, as an
    /// unblended layer is.
    pub fn for_blend(&self, mode: UiBlendMode) -> &UiCompositeFlavours {
        match mode {
            UiBlendMode::Multiply => &self.multiply,
            UiBlendMode::Screen => &self.screen,
            UiBlendMode::PlusLighter => &self.plus_lighter,
            UiBlendMode::Darken => &self.darken,
            UiBlendMode::Lighten => &self.lighten,
            UiBlendMode::Normal
            | UiBlendMode::Overlay
            | UiBlendMode::ColorDodge
            | UiBlendMode::ColorBurn
            | UiBlendMode::HardLight
            | UiBlendMode::SoftLight
            | UiBlendMode::Difference
            | UiBlendMode::Exclusion
            | UiBlendMode::Hue
            | UiBlendMode::Saturation
            | UiBlendMode::Color
            | UiBlendMode::Luminosity => &self.over,
        }
    }
}
