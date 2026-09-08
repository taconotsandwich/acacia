//! The pipelines a pass that cuts shaped clips draws through.
//!
//! Everything drawn into an attachment with a stencil has to say so in its own
//! state, so a pass that carries one needs a flavour of every pipeline it uses
//! beside the flavour without. That is what this holds: the five batch kinds
//! testing the stencil, the two full-quad steps ignoring it, and the two the
//! marking itself is done with.
//!
//! Each shape erases pixels outside itself from an initially filled stencil.
//! One bit holds the intersection regardless of nesting depth.

use acacia_gpu::{GpuDevice, GpuError};

/// The attachment a UI pass carries to cut shaped clips.
///
/// It is this crate's own rather than the engine's configured depth format,
/// which is not required to have a stencil at all, and it is a format every
/// WebGPU device is required to support.
pub const UI_STENCIL_FORMAT: acacia_gpu::api::TextureFormat =
    acacia_gpu::api::TextureFormat::Depth24PlusStencil8;

/// Everything a pass with a stencil attachment draws with.
pub struct UiStencilPipelines {
    pub rect: acacia_gpu::api::RenderPipeline,
    pub text: acacia_gpu::api::RenderPipeline,
    pub shadow: acacia_gpu::api::RenderPipeline,
    pub image: acacia_gpu::api::RenderPipeline,
    pub gradient: acacia_gpu::api::RenderPipeline,
    /// A composite reapplies the clips inherited by its isolated source.
    pub composite: acacia_gpu::api::RenderPipeline,
    pub capture: acacia_gpu::api::RenderPipeline,
    pub layer_clear: acacia_gpu::api::RenderPipeline,
    /// Erases the exterior of one shape from the current intersection.
    pub mask: acacia_gpu::api::RenderPipeline,
    /// Fills or clears the stencil inside the scissor using the reference value.
    pub reset: acacia_gpu::api::RenderPipeline,
}

/// What the stencil flavours are built from: the same modules and layouts the
/// plain flavours use, since the only thing that differs is the state.
pub(super) struct UiStencilInputs<'a> {
    pub target_format: acacia_gpu::api::TextureFormat,
    pub rect: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub text: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub shadow: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub image: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub gradient: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub composite: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub layer_clear: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
    pub mask: (
        &'a acacia_gpu::api::PipelineLayout,
        &'a acacia_gpu::api::ShaderModule,
    ),
}

impl UiStencilPipelines {
    pub(super) fn new(gpu: &GpuDevice, inputs: UiStencilInputs<'_>) -> Result<Self, GpuError> {
        let format = inputs.target_format;
        let test = test_state();
        let ignore = state(
            face(
                acacia_gpu::api::CompareFunction::Always,
                acacia_gpu::api::StencilOperation::Keep,
            ),
            0x00,
        );
        Ok(Self {
            rect: super::create_ui_pipeline(
                gpu,
                "ui_rect_stencil",
                inputs.rect.0,
                inputs.rect.1,
                format,
                Some(test.clone()),
            )?,
            text: super::create_ui_pipeline(
                gpu,
                "ui_text_stencil",
                inputs.text.0,
                inputs.text.1,
                format,
                Some(test.clone()),
            )?,
            shadow: super::create_ui_pipeline(
                gpu,
                "ui_shadow_stencil",
                inputs.shadow.0,
                inputs.shadow.1,
                format,
                Some(test.clone()),
            )?,
            image: super::create_ui_pipeline(
                gpu,
                "ui_image_stencil",
                inputs.image.0,
                inputs.image.1,
                format,
                Some(test.clone()),
            )?,
            gradient: super::create_ui_pipeline(
                gpu,
                "ui_gradient_stencil",
                inputs.gradient.0,
                inputs.gradient.1,
                format,
                Some(test.clone()),
            )?,
            composite: super::create_composite_pipeline(
                gpu,
                "ui_composite_stencil",
                inputs.composite.0,
                inputs.composite.1,
                ("vs_main", "fs_main"),
                format,
                Some(acacia_gpu::api::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                Some(test.clone()),
            )?,
            capture: super::create_composite_pipeline(
                gpu,
                "ui_backdrop_capture",
                inputs.composite.0,
                inputs.composite.1,
                ("vs_capture", "fs_main"),
                format,
                None,
                Some(ignore.clone()),
            )?,
            layer_clear: super::create_composite_pipeline(
                gpu,
                "ui_layer_clear_stencil",
                inputs.layer_clear.0,
                inputs.layer_clear.1,
                ("vs_clear", "fs_clear"),
                format,
                None,
                Some(ignore),
            )?,
            mask: create_mask_pipeline(
                gpu,
                "ui_clip_mask",
                inputs.mask.0,
                inputs.mask.1,
                ("vs_mask", "fs_mask"),
                format,
                state(
                    face(
                        acacia_gpu::api::CompareFunction::Always,
                        acacia_gpu::api::StencilOperation::Replace,
                    ),
                    0xff,
                ),
            )?,
            reset: create_mask_pipeline(
                gpu,
                "ui_clip_mask_reset",
                inputs.mask.0,
                inputs.mask.1,
                ("vs_reset", "fs_reset"),
                format,
                state(
                    face(
                        acacia_gpu::api::CompareFunction::Always,
                        acacia_gpu::api::StencilOperation::Replace,
                    ),
                    0xff,
                ),
            )?,
        })
    }
}

/// One face of a stencil test. Both faces are given the same one: a UI quad has
/// no back to speak of, and the clip it is under does not depend on which way
/// its triangles happen to wind.
fn face(
    compare: acacia_gpu::api::CompareFunction,
    pass_op: acacia_gpu::api::StencilOperation,
) -> acacia_gpu::api::StencilFaceState {
    acacia_gpu::api::StencilFaceState {
        compare,
        fail_op: acacia_gpu::api::StencilOperation::Keep,
        depth_fail_op: acacia_gpu::api::StencilOperation::Keep,
        pass_op,
    }
}

/// The attachment state a stencil pipeline carries. The depth half is along for
/// the ride -- a stencil has nowhere else to live -- so it is read as always
/// passing and never written.
fn state(
    front: acacia_gpu::api::StencilFaceState,
    write_mask: u32,
) -> acacia_gpu::api::DepthStencilState {
    acacia_gpu::api::DepthStencilState {
        format: UI_STENCIL_FORMAT,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_gpu::api::CompareFunction::Always),
        stencil: acacia_gpu::api::StencilState {
            front,
            back: front,
            read_mask: 0xff,
            write_mask,
        },
        bias: acacia_gpu::api::DepthBiasState::default(),
    }
}

/// A pipeline that draws nothing but a mark in the stencil: the colour target
/// is still declared, because the pass has one, and nothing is written to it.
fn create_mask_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &acacia_gpu::api::PipelineLayout,
    module: &acacia_gpu::api::ShaderModule,
    (vertex_entry, fragment_entry): (&'static str, &'static str),
    target_format: acacia_gpu::api::TextureFormat,
    depth_stencil: acacia_gpu::api::DepthStencilState,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module,
            entry_point: Some(vertex_entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module,
            entry_point: Some(fragment_entry),
            targets: &[Some(acacia_gpu::api::ColorTargetState {
                format: target_format,
                blend: None,
                write_mask: acacia_gpu::api::ColorWrites::empty(),
            })],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: Some(depth_stencil),
        multisample: acacia_gpu::api::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn test_state() -> acacia_gpu::api::DepthStencilState {
    state(
        face(
            acacia_gpu::api::CompareFunction::Equal,
            acacia_gpu::api::StencilOperation::Keep,
        ),
        0x00,
    )
}
