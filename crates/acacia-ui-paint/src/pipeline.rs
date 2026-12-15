mod blend;
use std::collections::BTreeSet;

use acacia_gpu::{GpuDevice, GpuError};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::clip::UIClipMaskUniform;
use crate::instance::{UICompositeUniform, UIGradientStopGpu};

mod formats;
mod layouts;
mod path;
mod planar;
mod stencil;

pub use formats::UIPipelines;
pub use stencil::{UI_STENCIL_FORMAT, UIStencilPipelines};

pub struct UIPipelineRes {
    pub target_format: acacia_rhi::TextureFormat,
    pub depth_format: acacia_rhi::TextureFormat,
    pub view_matrix_stride: u32,
    pub rect_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_pipeline: acacia_gpu::api::RenderPipeline,
    pub planar: planar::UIYuvPipelines,
    pub nv12: planar::UIYuvPipelines,
    pub path: path::UIPathPipelines,
    pub image_pipeline: acacia_gpu::api::RenderPipeline,
    /// The analytic gradient pipeline reading instances and colour stops directly.
    pub gradient_pipeline: acacia_gpu::api::RenderPipeline,
    pub rect_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub image_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub gradient_depth_pipeline: acacia_gpu::api::RenderPipeline,
    pub rect_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub text_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub shadow_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub image_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    pub gradient_depth_always_pipeline: acacia_gpu::api::RenderPipeline,
    /// A layer's composite, one set per blend state.
    pub composite: blend::UICompositePipelines,
    /// The flavour of every pipeline above that a pass carrying a stencil
    /// attachment draws through, and the two the marking itself is done with.
    pub stencil: UIStencilPipelines,
    pub view_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub text_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub gradient_stops_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The uniform, the surface and its sampler, in one group: a composite
    /// binds a texture the render graph owns, so its group is built per draw
    /// and there is nothing to gain from splitting it.
    pub composite_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The view a clip shape is projected through and the shape itself, both
    /// bound dynamically: one group serves every shape the frame cuts with.
    pub clip_mask_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The spacing between two composites in the uniform buffer, which is the
    /// device's uniform offset alignment rather than the struct's own size.
    pub composite_stride: u32,
    /// The same, for the clip shapes.
    pub clip_mask_stride: u32,
    pub sampler: acacia_gpu::api::Sampler,
    /// The nearest-texel sampler `image-rendering: pixelated` binds. It shares
    /// `text_bg_layout` with the linear one -- a filtering sampler binding
    /// accepts a nearest sampler -- so choosing between them costs a bind
    /// group, never a pipeline or a layout.
    pub sampler_pixelated: acacia_gpu::api::Sampler,
}

/// The size of one [`UICompositeUniform`], which the composite bind group
/// layout states as its minimum binding size.
const COMPOSITE_UNIFORM_SIZE: u64 = std::mem::size_of::<UICompositeUniform>() as u64;

/// The size of one [`UIClipMaskUniform`], stated the same way.
const CLIP_MASK_UNIFORM_SIZE: u64 = std::mem::size_of::<UIClipMaskUniform>() as u64;

/// The size of one [`UIGradientStopGpu`] element in the stop storage buffer.
const GRADIENT_STOP_SIZE: u64 = std::mem::size_of::<UIGradientStopGpu>() as u64;

/// One view matrix, which is what the view binding of a group holds.
const VIEW_MATRIX_SIZE: u64 = 64;

fn align_to(value: u64, alignment: u64) -> u64 {
    if alignment <= 1 {
        value
    } else {
        value.div_ceil(alignment) * alignment
    }
}

fn depth_state(
    format: acacia_rhi::TextureFormat,
    depth_compare: acacia_core::CompareFunction,
) -> acacia_rhi::DepthStencilState {
    acacia_rhi::DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(depth_compare),
        stencil: acacia_rhi::StencilState::default(),
        bias: acacia_rhi::DepthBiasState::default(),
    }
}

/// The full-quad pipelines: a composite and the clear that precedes it.
///
/// They differ from the instanced UI pipelines in the two ways that matter
/// here -- they name their own entry points, and they choose their own blend --
/// so they are built from their own descriptor rather than through
/// [`create_ui_pipeline`].
#[allow(clippy::too_many_arguments)]
fn create_composite_pipeline(
    gpu: &GpuDevice,
    label: &str,
    layout: &acacia_gpu::api::PipelineLayout,
    module: &acacia_gpu::api::ShaderModule,
    (vertex_entry, fragment_entry): (&'static str, &'static str),
    target_format: acacia_rhi::TextureFormat,
    blend: Option<acacia_rhi::BlendState>,
    depth_stencil: Option<acacia_rhi::DepthStencilState>,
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
            targets: &[Some(acacia_rhi::ColorTargetState {
                format: target_format,
                blend,
                write_mask: acacia_rhi::ColorWrites::ALL,
            })],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil,
        multisample: acacia_rhi::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_ui_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &acacia_gpu::api::PipelineLayout,
    module: &acacia_gpu::api::ShaderModule,
    target_format: acacia_rhi::TextureFormat,
    depth_state: Option<acacia_rhi::DepthStencilState>,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module,
            entry_point: Some("fs_main"),
            targets: &[Some(acacia_rhi::ColorTargetState {
                format: target_format,
                blend: Some(acacia_rhi::BlendState::ALPHA_BLENDING),
                write_mask: acacia_rhi::ColorWrites::ALL,
            })],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: depth_state,
        multisample: acacia_rhi::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// What a pipeline set binds through, whatever format it draws into. The
/// upload builds the frame's bind groups against these, so every set that
/// shares them draws from the same groups.
struct UISharedBindings {
    view_bg_layout: acacia_gpu::api::BindGroupLayout,
    text_bg_layout: acacia_gpu::api::BindGroupLayout,
    gradient_stops_bg_layout: acacia_gpu::api::BindGroupLayout,
    composite_bg_layout: acacia_gpu::api::BindGroupLayout,
    clip_mask_bg_layout: acacia_gpu::api::BindGroupLayout,
    planar_layout: acacia_gpu::api::BindGroupLayout,
    nv12_layout: acacia_gpu::api::BindGroupLayout,
    sampler: acacia_gpu::api::Sampler,
    sampler_pixelated: acacia_gpu::api::Sampler,
}

impl UIPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let shared = UISharedBindings {
            view_bg_layout: layouts::view_bg_layout(gpu)?,
            text_bg_layout: layouts::text_bg_layout(gpu)?,
            gradient_stops_bg_layout: layouts::gradient_stops_bg_layout(gpu)?,
            composite_bg_layout: layouts::composite_bg_layout(gpu)?,
            clip_mask_bg_layout: layouts::clip_mask_bg_layout(gpu)?,
            planar_layout: planar::source_layout(gpu, "ui_planar_source", 3)?,
            nv12_layout: planar::source_layout(gpu, "ui_nv12_source", 2)?,
            sampler: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("ui_atlas_sampler".into()),
                mag_filter: acacia_core::FilterMode::Linear,
                min_filter: acacia_core::FilterMode::Linear,
                ..Default::default()
            })?,
            sampler_pixelated: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("ui_pixelated_sampler".into()),
                mag_filter: acacia_core::FilterMode::Nearest,
                min_filter: acacia_core::FilterMode::Nearest,
                ..Default::default()
            })?,
        };
        Self::build(gpu, shaders, shared, target_format, depth_format)
    }

    /// The same pipelines drawing into `target_format`. They bind through this
    /// set's layouts and samplers, so the groups built for one serve both.
    pub fn with_target_format(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_format: acacia_rhi::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let shared = UISharedBindings {
            view_bg_layout: self.view_bg_layout.clone(),
            text_bg_layout: self.text_bg_layout.clone(),
            gradient_stops_bg_layout: self.gradient_stops_bg_layout.clone(),
            composite_bg_layout: self.composite_bg_layout.clone(),
            clip_mask_bg_layout: self.clip_mask_bg_layout.clone(),
            planar_layout: self.planar.layout.clone(),
            nv12_layout: self.nv12.layout.clone(),
            sampler: self.sampler.clone(),
            sampler_pixelated: self.sampler_pixelated.clone(),
        };
        Self::build(gpu, shaders, shared, target_format, self.depth_format)
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        shared: UISharedBindings,
        target_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let UISharedBindings {
            view_bg_layout,
            text_bg_layout,
            gradient_stops_bg_layout,
            composite_bg_layout,
            clip_mask_bg_layout,
            planar_layout,
            nv12_layout,
            sampler,
            sampler_pixelated,
        } = shared;
        let view_matrix_stride = align_to(64, u64::from(gpu.limits().min_uniform_buffer_offset_alignment)) as u32;

        let rect_package = fixed_package(shaders, "ui_rect", target_format)?;
        let text_package = fixed_package(shaders, "ui_text", target_format)?;
        let shadow_package = fixed_package(shaders, "ui_shadow", target_format)?;
        let image_package = fixed_package(shaders, "ui_image", target_format)?;
        let gradient_package = fixed_package(shaders, "ui_gradient", target_format)?;
        let rect_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_rect_shader"),
            package: &rect_package,
        })?;
        let text_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_text_shader"),
            package: &text_package,
        })?;
        let shadow_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_shadow_shader"),
            package: &shadow_package,
        })?;
        let image_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_image_shader"),
            package: &image_package,
        })?;
        let gradient_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_gradient_shader"),
            package: &gradient_package,
        })?;

        let rect_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_rect_pipeline"),
            bind_group_layouts: &[Some(&view_bg_layout)],
            immediate_size: 0,
        })?;
        let shadow_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_shadow_pipeline"),
            bind_group_layouts: &[Some(&view_bg_layout)],
            immediate_size: 0,
        })?;
        let text_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_text_pipeline"),
            bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
            immediate_size: 0,
        })?;

        let rect_pipeline =
            create_ui_pipeline(gpu, "ui_rect", &rect_pipeline_layout, &rect_module, target_format, None)?;
        let rect_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_rect_depth",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::LessEqual)),
        )?;
        let rect_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_rect_depth_always",
            &rect_pipeline_layout,
            &rect_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::Always)),
        )?;
        let text_pipeline =
            create_ui_pipeline(gpu, "ui_text", &text_pipeline_layout, &text_module, target_format, None)?;
        let text_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_text_depth",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::LessEqual)),
        )?;
        let text_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_text_depth_always",
            &text_pipeline_layout,
            &text_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::Always)),
        )?;
        let shadow_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            None,
        )?;
        let shadow_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow_depth",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::LessEqual)),
        )?;
        let shadow_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_shadow_depth_always",
            &shadow_pipeline_layout,
            &shadow_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::Always)),
        )?;

        let image_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_image_pipeline"),
            bind_group_layouts: &[Some(&view_bg_layout), Some(&text_bg_layout)],
            immediate_size: 0,
        })?;

        let image_pipeline = create_ui_pipeline(
            gpu,
            "ui_image",
            &image_pipeline_layout,
            &image_module,
            target_format,
            None,
        )?;
        let image_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_image_depth",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::LessEqual)),
        )?;
        let image_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_image_depth_always",
            &image_pipeline_layout,
            &image_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::Always)),
        )?;

        let gradient_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_gradient_pipeline"),
            bind_group_layouts: &[Some(&view_bg_layout), Some(&gradient_stops_bg_layout)],
            immediate_size: 0,
        })?;

        let gradient_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            None,
        )?;
        let gradient_depth_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient_depth",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::LessEqual)),
        )?;
        let gradient_depth_always_pipeline = create_ui_pipeline(
            gpu,
            "ui_gradient_depth_always",
            &gradient_pipeline_layout,
            &gradient_module,
            target_format,
            Some(depth_state(depth_format, acacia_core::CompareFunction::Always)),
        )?;
        let composite_package = fixed_package(shaders, "ui_composite", target_format)?;
        let composite_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_composite_shader"),
            package: &composite_package,
        })?;
        let composite_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_composite_pipeline"),
            bind_group_layouts: &[Some(&composite_bg_layout)],
            immediate_size: 0,
        })?;
        let layer_clear_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_layer_clear_pipeline"),
            bind_group_layouts: &[],
            immediate_size: 0,
        })?;
        let composite = blend::UICompositePipelines::new(
            gpu,
            &composite_pipeline_layout,
            &composite_module,
            target_format,
            depth_format,
        )?;

        let clip_mask_package = plain_package(shaders, "ui_clip_mask")?;
        let clip_mask_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_clip_mask_shader"),
            package: &clip_mask_package,
        })?;
        let clip_mask_pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_clip_mask_pipeline"),
            bind_group_layouts: &[Some(&clip_mask_bg_layout)],
            immediate_size: 0,
        })?;
        let stencil = UIStencilPipelines::new(
            gpu,
            stencil::UIStencilInputs {
                target_format,
                rect: (&rect_pipeline_layout, &rect_module),
                text: (&text_pipeline_layout, &text_module),
                shadow: (&shadow_pipeline_layout, &shadow_module),
                image: (&image_pipeline_layout, &image_module),
                gradient: (&gradient_pipeline_layout, &gradient_module),
                composite: (&composite_pipeline_layout, &composite_module),
                layer_clear: (&layer_clear_pipeline_layout, &composite_module),
                mask: (&clip_mask_pipeline_layout, &clip_mask_module),
            },
        )?;

        let planar = planar::UIYuvPipelines::new(
            gpu,
            shaders,
            &view_bg_layout,
            target_format,
            depth_format,
            planar::UIYuvPipelineInputs {
                layout: planar_layout,
                variant_define: "PLANAR_YUV",
                labels: [
                    "ui_planar_image",
                    "ui_planar_image_depth",
                    "ui_planar_image_depth_always",
                    "ui_planar_image_stencil",
                ],
            },
        )?;
        let nv12 = planar::UIYuvPipelines::new(
            gpu,
            shaders,
            &view_bg_layout,
            target_format,
            depth_format,
            planar::UIYuvPipelineInputs {
                layout: nv12_layout,
                variant_define: "NV12_YUV",
                labels: [
                    "ui_nv12_image",
                    "ui_nv12_image_depth",
                    "ui_nv12_image_depth_always",
                    "ui_nv12_image_stencil",
                ],
            },
        )?;

        let path = path::UIPathPipelines::new(gpu, shaders, &view_bg_layout, target_format, depth_format)?;
        Ok(Self {
            path,
            target_format,
            depth_format,
            view_matrix_stride,
            rect_pipeline,
            text_pipeline,
            shadow_pipeline,
            image_pipeline,
            planar,
            nv12,
            gradient_pipeline,
            rect_depth_pipeline,
            text_depth_pipeline,
            shadow_depth_pipeline,
            image_depth_pipeline,
            gradient_depth_pipeline,
            rect_depth_always_pipeline,
            text_depth_always_pipeline,
            shadow_depth_always_pipeline,
            image_depth_always_pipeline,
            gradient_depth_always_pipeline,
            composite,
            stencil,
            view_bg_layout,
            text_bg_layout,
            gradient_stops_bg_layout,
            composite_bg_layout,
            clip_mask_bg_layout,
            composite_stride: align_to(
                COMPOSITE_UNIFORM_SIZE,
                u64::from(gpu.limits().min_uniform_buffer_offset_alignment),
            ) as u32,
            clip_mask_stride: align_to(
                CLIP_MASK_UNIFORM_SIZE,
                u64::from(gpu.limits().min_uniform_buffer_offset_alignment),
            ) as u32,
            sampler,
            sampler_pixelated,
        })
    }

    pub(crate) fn yuv(&self, kind: crate::gpu_buffers::YuvSourceKind) -> &planar::UIYuvPipelines {
        match kind {
            crate::gpu_buffers::YuvSourceKind::Planar => &self.planar,
            crate::gpu_buffers::YuvSourceKind::Nv12 => &self.nv12,
        }
    }
}

/// A variant set with one member: nothing about it depends on the target.
fn plain_package(shaders: &ShaderLibrary, name: &str) -> Result<acacia_gpu::ShaderArtifactPackage, ShaderError> {
    shaders.package(&VariantKey::new(name, BTreeSet::new())).cloned()
}

fn fixed_package(
    shaders: &ShaderLibrary,
    name: &str,
    target_format: acacia_rhi::TextureFormat,
) -> Result<acacia_gpu::ShaderArtifactPackage, ShaderError> {
    let defines = if target_format.is_srgb() {
        BTreeSet::new()
    } else {
        ["TARGET_NEEDS_SRGB_ENCODE".to_string()].into_iter().collect()
    };
    shaders.package(&VariantKey::new(name, defines)).cloned()
}
