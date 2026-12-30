use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use super::*;
use crate::opaque_batches::compact::{CachedCompactPipeline, ShadowCullScope};
use acacia_gpu::StreamedBuffer;
use acacia_shader::{ShaderError, ShaderLibrary};

#[path = "depth_pipelines.rs"]
mod depth_pipelines;
#[cfg(test)]
pub(super) use depth_pipelines::{depth_bias_state, depth_primitive_state, depth_primitive_state_for};
use depth_pipelines::{depth_pipeline_from_module, depth_shader_module, effective_depth_bias};

const MAX_CUSTOM_BIAS_PIPELINES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ShadowPipelineVariant {
    Single,
    PointFace,
    CascadeMultiview,
    PointCubeMultiview,
    SpotMultiview,
}

impl ShadowPipelineVariant {
    fn mirrored_view(self) -> bool {
        matches!(self, Self::PointFace | Self::PointCubeMultiview)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CustomBiasPipelineKey {
    variant: ShadowPipelineVariant,
    two_sided: bool,
    constant: i32,
    slope_bits: u32,
}

struct DepthVariantResources {
    label: &'static str,
    module: acacia_gpu::api::ShaderModule,
    layout: acacia_gpu::api::PipelineLayout,
    multiview_mask: Option<std::num::NonZeroU32>,
}

pub(super) enum ShadowPipelineRef<'a> {
    Borrowed(&'a acacia_gpu::api::RenderPipeline),
    Owned(Arc<acacia_gpu::api::RenderPipeline>),
}

impl Deref for ShadowPipelineRef<'_> {
    type Target = acacia_gpu::api::RenderPipeline;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Borrowed(pipeline) => pipeline,
            Self::Owned(pipeline) => pipeline,
        }
    }
}

fn resolved_bias_vec(override_bias: Option<ShadowBias>, config: &ShadowConfig) -> [f32; 4] {
    match override_bias {
        Some(bias) => [bias.depth, bias.slope, bias.normal, 0.0],
        None => [config.depth_bias, config.slope_bias, config.normal_bias, 0.0],
    }
}

/// GPU resources for the shadow depth pass and the shadow uniform consumed by
/// the deferred lighting pass.
pub struct ShadowDepthPipelineRes {
    pub(super) prepared_frame: Option<super::output::ShadowFrameSetup>,
    /// Single view-projection depth pipeline. Renders one shadow tile per draw
    /// into a cascade atlas tile or a single local-shadow array layer.
    pub pipeline: acacia_gpu::api::RenderPipeline,
    pub(super) two_sided_pipeline: acacia_gpu::api::RenderPipeline,
    pub(super) area_pipeline: acacia_gpu::api::RenderPipeline,
    pub(super) area_two_sided_pipeline: acacia_gpu::api::RenderPipeline,
    /// Single-layer depth pipeline for mirrored point-light cube faces (`FrontFace::Cw`).
    pub(super) point_face_pipeline: acacia_gpu::api::RenderPipeline,
    pub light_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub model_bg_layout: GpuBindGroupLayoutId,
    pub shadow_uniform_buffer: GpuBufferId,
    /// Multiview cascade depth pipeline, built with
    /// `multiview_mask = (1 << cascade_count) - 1`. `Some` whenever
    /// `config.cascade_count >= 1`; `AcaciaShadowFeature` only *uses* it when the
    /// device supports at least that many multiview views. Rebuilt with the rest
    /// of this resource when the shadow config (and thus `cascade_count`) changes.
    pub cascade_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub(super) cascade_two_sided_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the cascade view-projection uniform array (group 0
    /// of `cascade_pipeline`).
    pub cascade_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding `[mat4x4; MAX_CASCADES]` of cascade VPs.
    pub cascade_vp_buffer: GpuBufferId,
    /// Cascade count `cascade_pipeline` was built for (its multiview mask).
    pub cascade_count: u32,
    /// Per-layer resolution of the cascade depth array.
    pub cascade_resolution: u32,
    /// Multiview point-cube depth pipeline, built with
    /// `multiview_mask = (1 << 6) - 1` (six cube faces per pass). `Some`
    /// whenever the device supports multiview at least six views; used to render
    /// each point light's six faces into its window of the `shadow_point_cubes`
    /// depth cube-array.
    pub point_cube_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub(super) point_cube_two_sided_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the per-light cube-face view-projection uniform
    /// (group 0 of `point_cube_pipeline`).
    pub point_cube_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding, per point light, six face VPs padded to the
    /// device's uniform-offset alignment (`point_cube_vp_stride` bytes each).
    pub point_cube_vp_buffer: GpuBufferId,
    /// Per-light stride (bytes) within `point_cube_vp_buffer`.
    pub point_cube_vp_stride: u64,
    /// Per-face resolution of the point-cube depth array.
    pub point_cube_resolution: u32,
    /// Multiview spot depth pipeline, built with
    /// `multiview_mask = (1 << SPOT_MULTIVIEW_VIEWS) - 1`. `Some` whenever the
    /// device supports at least that many multiview views; used to render a window
    /// of spot lights into contiguous layers of the `shadow_spot_array` depth
    /// `Texture2dArray`.
    pub spot_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub(super) spot_two_sided_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub(super) area_spot_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub(super) area_spot_two_sided_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the per-window spot view-projection uniform (group 0
    /// of `spot_pipeline`).
    pub spot_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding, per spot multiview window, `SPOT_MULTIVIEW_VIEWS`
    /// VPs padded to the device's uniform-offset alignment (`spot_vp_stride`
    /// bytes each).
    pub spot_vp_buffer: GpuBufferId,
    /// Per-window stride (bytes) within `spot_vp_buffer`.
    pub spot_vp_stride: u64,
    /// Per-layer resolution of the spot depth array.
    pub spot_array_resolution: u32,
    default_depth_bias: f32,
    default_slope_bias: f32,
    single_variant: DepthVariantResources,
    cascade_variant: Option<DepthVariantResources>,
    point_cube_variant: Option<DepthVariantResources>,
    spot_variant: Option<DepthVariantResources>,
    custom_bias_pipelines: Mutex<HashMap<CustomBiasPipelineKey, Arc<acacia_gpu::api::RenderPipeline>>>,
    shadow_uniform_snapshot: UploadSnapshot,
    cascade_vp_snapshot: UploadSnapshot,
    point_cube_vp_snapshots: Vec<UploadSnapshot>,
    spot_vp_snapshots: Vec<UploadSnapshot>,
    /// The view-projection of each tile the `shadow_csm` pass draws, in the
    /// order it draws them.
    pub(super) tile_view_projections: StreamedBuffers,
    /// Cached compaction compute pipeline shared across shadow views.
    pub(crate) cull_pipeline: Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
    /// Per-pass uniform streams for frame-scoped local shadow culls.
    pub(crate) cull_params_frame: StreamedBuffers,
    /// Per-pass uniform streams for output-scoped cascade/atlas shadow culls.
    pub(crate) cull_params_output: StreamedBuffers,
    /// Per-pass storage streams for frame-scoped shadow compaction input words.
    pub(crate) cull_input_frame: StreamedBuffers,
    /// Per-pass storage streams for output-scoped shadow compaction input words.
    pub(crate) cull_input_output: StreamedBuffers,
    /// Per-pass template streams copied on the GPU to reset frame-scoped shadow indirect args.
    pub(crate) cull_templates_frame: StreamedBuffers,
    /// Per-pass template streams copied on the GPU to reset output-scoped shadow indirect args.
    pub(crate) cull_templates_output: StreamedBuffers,
}

impl ShadowDepthPipelineRes {
    pub(crate) fn cull_params(&self, scope: ShadowCullScope, slot: usize) -> StreamedBuffer {
        match scope {
            ShadowCullScope::Frame => self.cull_params_frame.get(slot),
            ShadowCullScope::Output => self.cull_params_output.get(slot),
        }
    }

    pub(crate) fn cull_input(&self, scope: ShadowCullScope, slot: usize) -> StreamedBuffer {
        match scope {
            ShadowCullScope::Frame => self.cull_input_frame.get(slot),
            ShadowCullScope::Output => self.cull_input_output.get(slot),
        }
    }

    pub(crate) fn cull_templates(&self, scope: ShadowCullScope, slot: usize) -> StreamedBuffer {
        match scope {
            ShadowCullScope::Frame => self.cull_templates_frame.get(slot),
            ShadowCullScope::Output => self.cull_templates_output.get(slot),
        }
    }

    /// Resolve the paired front-culled and two-sided depth pipelines for
    /// `variant` with an optional per-light bias override.
    pub(super) fn pipelines_for(
        &self,
        gpu: &GpuDevice,
        variant: ShadowPipelineVariant,
        bias_override: Option<ShadowBias>,
        area: bool,
    ) -> Option<(ShadowPipelineRef<'_>, ShadowPipelineRef<'_>)> {
        let culled = self.pipeline_for(gpu, variant, bias_override, area, false)?;
        let two_sided = self.pipeline_for(gpu, variant, bias_override, area, true)?;
        Some((culled, two_sided))
    }

    /// Resolve the depth pipeline for `variant` with an optional per-light bias
    /// override. Default or matching bias values borrow the prebuilt pipeline
    /// without locking or allocating; distinct overrides cache up to
    /// `MAX_CUSTOM_BIAS_PIPELINES` compiled pipelines.
    pub(super) fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        variant: ShadowPipelineVariant,
        bias_override: Option<ShadowBias>,
        area: bool,
        two_sided: bool,
    ) -> Option<ShadowPipelineRef<'_>> {
        let default_pipeline = match (variant, area, two_sided) {
            (ShadowPipelineVariant::Single, false, false) => Some(&self.pipeline),
            (ShadowPipelineVariant::Single, false, true) => Some(&self.two_sided_pipeline),
            (ShadowPipelineVariant::Single, true, false) => Some(&self.area_pipeline),
            (ShadowPipelineVariant::Single, true, true) => Some(&self.area_two_sided_pipeline),
            (ShadowPipelineVariant::PointFace, _, false) => Some(&self.point_face_pipeline),
            (ShadowPipelineVariant::PointFace, _, true) => Some(&self.two_sided_pipeline),
            (ShadowPipelineVariant::CascadeMultiview, _, false) => self.cascade_pipeline.as_ref(),
            (ShadowPipelineVariant::CascadeMultiview, _, true) => self.cascade_two_sided_pipeline.as_ref(),
            (ShadowPipelineVariant::PointCubeMultiview, _, false) => self.point_cube_pipeline.as_ref(),
            (ShadowPipelineVariant::PointCubeMultiview, _, true) => self.point_cube_two_sided_pipeline.as_ref(),
            (ShadowPipelineVariant::SpotMultiview, false, false) => self.spot_pipeline.as_ref(),
            (ShadowPipelineVariant::SpotMultiview, false, true) => self.spot_two_sided_pipeline.as_ref(),
            (ShadowPipelineVariant::SpotMultiview, true, false) => self.area_spot_pipeline.as_ref(),
            (ShadowPipelineVariant::SpotMultiview, true, true) => self.area_spot_two_sided_pipeline.as_ref(),
        }?;

        let default_state = effective_depth_bias(self.default_depth_bias, self.default_slope_bias, None, area);
        let desired_state = effective_depth_bias(self.default_depth_bias, self.default_slope_bias, bias_override, area);
        if desired_state.constant == default_state.constant
            && desired_state.slope_scale.to_bits() == default_state.slope_scale.to_bits()
        {
            return Some(ShadowPipelineRef::Borrowed(default_pipeline));
        }

        let key = CustomBiasPipelineKey {
            variant,
            two_sided,
            constant: desired_state.constant,
            slope_bits: desired_state.slope_scale.to_bits(),
        };
        if let Ok(cache) = self.custom_bias_pipelines.lock()
            && let Some(cached) = cache.get(&key)
        {
            return Some(ShadowPipelineRef::Owned(Arc::clone(cached)));
        }

        let resources = match variant {
            ShadowPipelineVariant::Single | ShadowPipelineVariant::PointFace => Some(&self.single_variant),
            ShadowPipelineVariant::CascadeMultiview => self.cascade_variant.as_ref(),
            ShadowPipelineVariant::PointCubeMultiview => self.point_cube_variant.as_ref(),
            ShadowPipelineVariant::SpotMultiview => self.spot_variant.as_ref(),
        }?;
        let mode = if two_sided {
            acacia_core::ShadowCastingMode::TwoSided
        } else {
            acacia_core::ShadowCastingMode::On
        };
        let built = match depth_pipeline_from_module(
            gpu,
            resources.label,
            &resources.module,
            &resources.layout,
            desired_state,
            resources.multiview_mask,
            mode,
            variant.mirrored_view(),
        ) {
            Ok(pipeline) => Arc::new(pipeline),
            Err(error) => {
                tracing::warn!(%error, "failed to create custom shadow bias pipeline");
                return Some(ShadowPipelineRef::Borrowed(default_pipeline));
            }
        };
        if let Ok(mut cache) = self.custom_bias_pipelines.lock() {
            if cache.len() >= MAX_CUSTOM_BIAS_PIPELINES {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&built));
        }
        Some(ShadowPipelineRef::Owned(built))
    }
}

impl Resource for ShadowDepthPipelineRes {}

impl ShadowDepthPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        buffers: &mut BufferStore,
        bind_groups: &BindGroupStore,
        model_bg_layout: GpuBindGroupLayoutId,
        config: &ShadowConfig,
    ) -> Result<Self, ShaderError> {
        let light_vp_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("shadow_light_vp"),
        )?;

        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();

        let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("shadow_depth_pipeline"),
            bind_group_layouts: &[Some(&light_vp_bg_layout), Some(model_layout)],
            immediate_size: 0,
        })?;
        use acacia_core::ShadowCastingMode;
        let single_module = depth_shader_module(gpu, shaders, "shadow_depth")?;
        let default_bias = effective_depth_bias(config.depth_bias, config.slope_bias, None, false);
        let area_bias = effective_depth_bias(config.depth_bias, config.slope_bias, None, true);
        let pipeline = depth_pipeline_from_module(
            gpu,
            "shadow_depth",
            &single_module,
            &pipeline_layout,
            default_bias,
            None,
            ShadowCastingMode::On,
            false,
        )?;
        let two_sided_pipeline = depth_pipeline_from_module(
            gpu,
            "shadow_depth",
            &single_module,
            &pipeline_layout,
            default_bias,
            None,
            ShadowCastingMode::TwoSided,
            false,
        )?;
        let area_pipeline = depth_pipeline_from_module(
            gpu,
            "shadow_depth",
            &single_module,
            &pipeline_layout,
            area_bias,
            None,
            ShadowCastingMode::On,
            false,
        )?;
        let area_two_sided_pipeline = depth_pipeline_from_module(
            gpu,
            "shadow_depth",
            &single_module,
            &pipeline_layout,
            area_bias,
            None,
            ShadowCastingMode::TwoSided,
            false,
        )?;
        let point_face_pipeline = depth_pipeline_from_module(
            gpu,
            "shadow_depth",
            &single_module,
            &pipeline_layout,
            default_bias,
            None,
            ShadowCastingMode::On,
            true,
        )?;
        let single_variant = DepthVariantResources {
            label: "shadow_depth",
            module: single_module,
            layout: pipeline_layout,
            multiview_mask: None,
        };

        let shadow_uniform_buffer = buffers.create(
            gpu,
            &acacia_rhi::BufferDescriptor::labeled(
                "shadow_uniforms",
                std::mem::size_of::<ShadowBuffer>() as u64,
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
        );

        // --- Multiview cascade pipeline (one draw broadcast across cascade
        // array layers, indexed by `@builtin(view_index)`). ---
        let cascade_vp_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("shadow_cascade_vp_array"),
        )?;

        // Uniform array of cascade view-projections: [mat4x4<f32>; MAX_CASCADES].
        let cascade_vp_buffer = buffers.create(
            gpu,
            &acacia_rhi::BufferDescriptor::labeled(
                "shadow_cascade_vp_array",
                (std::mem::size_of::<[[f32; 4]; 4]>() * MAX_CASCADES) as u64,
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
        );

        let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
        let cascade_resolution = cascade_array_resolution(config, cascade_count);

        // Plain MULTIVIEW is a wgpu device feature the iOS Simulator (and some
        // other GPUs) do not enable. When it is absent, the multiview shader
        // module + pipeline fail validation, so we skip building them and leave
        // these `None`. Cascades use atlas tiles and local shadows use
        // single-layer passes when a multiview pipeline is unavailable.
        let (cascade_pipeline, cascade_two_sided_pipeline, cascade_variant) =
            if supports_multiview_views(gpu, cascade_count) {
                let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_depth_multiview_pipeline"),
                    bind_group_layouts: &[Some(&cascade_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;
                let mask = std::num::NonZeroU32::new((1u32 << cascade_count) - 1);
                let module = depth_shader_module(gpu, shaders, "shadow_depth_multiview")?;
                let built = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::On,
                    false,
                )?;
                let built_two_sided = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::TwoSided,
                    false,
                )?;
                (
                    Some(built),
                    Some(built_two_sided),
                    Some(DepthVariantResources {
                        label: "shadow_depth_multiview",
                        module,
                        layout,
                        multiview_mask: mask,
                    }),
                )
            } else {
                (None, None, None)
            };

        // --- Multiview point-cube pipeline (one draw broadcast across the six
        // cube faces of a point light, indexed by `@builtin(view_index)`). ---
        let point_cube_vp_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("shadow_point_cube_vp"),
        )?;

        let point_cube_vp_stride = point_cube_vp_stride(gpu);
        let point_cube_vp_buffer = buffers.create(
            gpu,
            &acacia_rhi::BufferDescriptor::labeled(
                "shadow_point_cube_vp",
                point_cube_vp_stride * MAX_POINT_SHADOWS as u64,
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
        );
        let point_cube_resolution = point_cube_resolution(config);

        let (point_cube_pipeline, point_cube_two_sided_pipeline, point_cube_variant) =
            if supports_multiview_views(gpu, POINT_SHADOW_FACE_COUNT) {
                let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_depth_cube_multiview_pipeline"),
                    bind_group_layouts: &[Some(&point_cube_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;
                let mask = std::num::NonZeroU32::new((1u32 << POINT_SHADOW_FACE_COUNT) - 1);
                let module = depth_shader_module(gpu, shaders, "shadow_depth_cube_multiview")?;
                let built = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_cube_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::On,
                    true,
                )?;
                let built_two_sided = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_cube_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::TwoSided,
                    true,
                )?;
                (
                    Some(built),
                    Some(built_two_sided),
                    Some(DepthVariantResources {
                        label: "shadow_depth_cube_multiview",
                        module,
                        layout,
                        multiview_mask: mask,
                    }),
                )
            } else {
                (None, None, None)
            };

        // --- Multiview spot pipeline (one draw broadcast across a window of spot
        // layers, indexed by `@builtin(view_index)`). ---
        let spot_vp_bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("shadow_spot_vp"),
        )?;

        let spot_vp_stride = spot_vp_stride(gpu);
        let spot_vp_buffer = buffers.create(
            gpu,
            &acacia_rhi::BufferDescriptor::labeled(
                "shadow_spot_vp",
                spot_vp_stride * SPOT_MULTIVIEW_WINDOWS as u64,
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
        );
        let spot_array_resolution = spot_array_resolution(config);

        let (spot_pipeline, spot_two_sided_pipeline, area_spot_pipeline, area_spot_two_sided_pipeline, spot_variant) =
            if supports_multiview_views(gpu, SPOT_MULTIVIEW_VIEWS) {
                let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_depth_spot_multiview_pipeline"),
                    bind_group_layouts: &[Some(&spot_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;
                let mask = std::num::NonZeroU32::new((1u32 << SPOT_MULTIVIEW_VIEWS) - 1);
                let module = depth_shader_module(gpu, shaders, "shadow_depth_spot_multiview")?;
                let normal = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_spot_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::On,
                    false,
                )?;
                let normal_two_sided = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_spot_multiview",
                    &module,
                    &layout,
                    default_bias,
                    mask,
                    ShadowCastingMode::TwoSided,
                    false,
                )?;
                let area = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_spot_multiview",
                    &module,
                    &layout,
                    area_bias,
                    mask,
                    ShadowCastingMode::On,
                    false,
                )?;
                let area_two_sided = depth_pipeline_from_module(
                    gpu,
                    "shadow_depth_spot_multiview",
                    &module,
                    &layout,
                    area_bias,
                    mask,
                    ShadowCastingMode::TwoSided,
                    false,
                )?;
                (
                    Some(normal),
                    Some(normal_two_sided),
                    Some(area),
                    Some(area_two_sided),
                    Some(DepthVariantResources {
                        label: "shadow_depth_spot_multiview",
                        module,
                        layout,
                        multiview_mask: mask,
                    }),
                )
            } else {
                (None, None, None, None, None)
            };

        Ok(Self {
            prepared_frame: None,
            pipeline,
            two_sided_pipeline,
            area_pipeline,
            area_two_sided_pipeline,
            point_face_pipeline,
            light_vp_bg_layout,
            model_bg_layout,
            shadow_uniform_buffer,
            cascade_pipeline,
            cascade_two_sided_pipeline,
            cascade_vp_bg_layout,
            cascade_vp_buffer,
            cascade_count,
            cascade_resolution,
            point_cube_pipeline,
            point_cube_two_sided_pipeline,
            point_cube_vp_bg_layout,
            point_cube_vp_buffer,
            point_cube_vp_stride,
            point_cube_resolution,
            spot_pipeline,
            spot_two_sided_pipeline,
            area_spot_pipeline,
            area_spot_two_sided_pipeline,
            spot_vp_bg_layout,
            spot_vp_buffer,
            spot_vp_stride,
            spot_array_resolution,
            default_depth_bias: config.depth_bias,
            default_slope_bias: config.slope_bias,
            single_variant,
            cascade_variant,
            point_cube_variant,
            spot_variant,
            custom_bias_pipelines: Mutex::new(HashMap::new()),
            shadow_uniform_snapshot: UploadSnapshot::default(),
            cascade_vp_snapshot: UploadSnapshot::default(),
            point_cube_vp_snapshots: (0..MAX_POINT_SHADOWS).map(|_| UploadSnapshot::default()).collect(),
            spot_vp_snapshots: (0..SPOT_MULTIVIEW_WINDOWS).map(|_| UploadSnapshot::default()).collect(),
            tile_view_projections: StreamedBuffers::new("shadow_cascade_vp", acacia_rhi::BufferUsages::UNIFORM),
            cull_pipeline: Arc::new(Mutex::new(None)),
            cull_params_frame: StreamedBuffers::new(
                "shadow_cull_params_frame",
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
            cull_params_output: StreamedBuffers::new(
                "shadow_cull_params_output",
                acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
            ),
            cull_input_frame: StreamedBuffers::new(
                "shadow_cull_input_frame",
                acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
            ),
            cull_input_output: StreamedBuffers::new(
                "shadow_cull_input_output",
                acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
            ),
            cull_templates_frame: StreamedBuffers::new(
                "shadow_cull_templates_frame",
                acacia_rhi::BufferUsages::COPY_SRC | acacia_rhi::BufferUsages::COPY_DST,
            ),
            cull_templates_output: StreamedBuffers::new(
                "shadow_cull_templates_output",
                acacia_rhi::BufferUsages::COPY_SRC | acacia_rhi::BufferUsages::COPY_DST,
            ),
        })
    }

    /// Upload the `ShadowBuffer` uniforms to the GPU.
    ///
    /// `use_cascade_array` selects the directional cascade sampling path in the
    /// lit shader: `true` reads cascades from the `shadow_cascades`
    /// `texture_depth_2d_array` (multiview path), `false` reads them from tiles
    /// of the 2D `shadow_atlas` (fallback path). It must match the path that
    /// `AcaciaShadowFeature::build` chose for this frame. When `true`, the cascade
    /// view-projection array uniform is uploaded as well.
    ///
    pub fn upload_shadow_uniforms(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        state: &ShadowState,
        config: &ShadowConfig,
        use_cascade_array: bool,
    ) {
        let mut buf = ShadowBuffer {
            light_vp: [[[0.0; 4]; 4]; MAX_CASCADES],
            cascade_uv_rects: [[0.0; 4]; MAX_CASCADES],
            split_depths: [0.0; MAX_CASCADES],
            cascade_count: state.cascades.len().min(MAX_CASCADES) as u32,
            local_shadow_count: state.local_shadows.len().min(MAX_LOCAL_SHADOW_SLOTS) as u32,
            filter_mode: config.filter as u32,
            use_cascade_array: use_cascade_array as u32,
            local_light_vp: [[[0.0; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
            local_uv_rects: [[0.0; 4]; MAX_LOCAL_SHADOW_SLOTS],
            cascade_bias: [resolved_bias_vec(state.directional_bias, config); MAX_CASCADES],
            local_bias: [[0.0; 4]; MAX_LOCAL_SHADOW_SLOTS],
        };

        let mut cascade_vps = [[[0.0f32; 4]; 4]; MAX_CASCADES];
        for (i, cascade) in state.cascades.iter().enumerate().take(MAX_CASCADES) {
            buf.light_vp[i] = cascade.view_proj.to_cols_array_2d();
            buf.cascade_uv_rects[i] = cascade.uv_rect;
            buf.split_depths[i] = cascade.split_depth;
            cascade_vps[i] = cascade.view_proj.to_cols_array_2d();
        }

        for (i, local_shadow) in state.local_shadows.iter().enumerate().take(MAX_LOCAL_SHADOW_SLOTS) {
            buf.local_light_vp[i] = local_shadow.view_proj.to_cols_array_2d();
            buf.local_uv_rects[i] = local_shadow.uv_rect;
            buf.local_bias[i] = resolved_bias_vec(local_shadow.bias, config);
        }

        self.shadow_uniform_snapshot
            .queue_if_changed(
                uploads,
                buffers,
                self.shadow_uniform_buffer,
                0,
                bytemuck::bytes_of(&buf),
            )
            .expect("failed to upload shadow uniforms");

        // The multiview cascade pass reads its per-cascade view-projection from
        // a dedicated uniform array (group 0). Keep it in sync with the cascades.
        if use_cascade_array {
            self.cascade_vp_snapshot
                .queue_if_changed(
                    uploads,
                    buffers,
                    self.cascade_vp_buffer,
                    0,
                    bytemuck::cast_slice(&cascade_vps),
                )
                .expect("failed to upload cascade view-projection array");
        }
    }

    /// Upload one point light's six cube-face view-projections into its padded
    /// sub-range of `point_cube_vp_buffer`. `cube_index` is the light's index in
    /// `[0, MAX_POINT_SHADOWS)`. Uses the cube-convention face VPs so the stored
    /// depth aligns with hardware cube sampling in the lit shader.
    pub fn upload_point_cube_view_projections(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        cube_index: u32,
        position: Vec3,
        range: f32,
    ) {
        if cube_index >= MAX_POINT_SHADOWS {
            return;
        }
        let mut face_vps = [[[0.0f32; 4]; 4]; POINT_SHADOW_FACE_COUNT as usize];
        for (face, slot) in face_vps.iter_mut().enumerate() {
            *slot = compute_point_cube_face_view_proj(position, face as u32, range).to_cols_array_2d();
        }
        let offset = cube_index as u64 * self.point_cube_vp_stride;
        self.point_cube_vp_snapshots[cube_index as usize]
            .queue_if_changed(
                uploads,
                buffers,
                self.point_cube_vp_buffer,
                offset,
                bytemuck::cast_slice(&face_vps),
            )
            .expect("failed to upload point-cube view-projection array");
    }

    /// Upload one spot multiview window's `SPOT_MULTIVIEW_VIEWS` view-projections
    /// into its padded sub-range of `spot_vp_buffer`. `window_index` is the
    /// window in `[0, SPOT_MULTIVIEW_WINDOWS)`; `vps` holds the present spots in
    /// window-local order (`view_index` 0..`vps.len()`, at most
    /// `SPOT_MULTIVIEW_VIEWS`). Unused trailing views (when the window is not
    /// full) are filled with the first present VP so the broadcast draw writes a
    /// valid -- but never sampled -- layer for them.
    pub fn upload_spot_view_projections(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        window_index: u32,
        vps: &[Mat4],
    ) {
        if window_index >= SPOT_MULTIVIEW_WINDOWS || vps.is_empty() {
            return;
        }
        let fill = vps[0];
        let mut window_vps = [fill.to_cols_array_2d(); SPOT_MULTIVIEW_VIEWS as usize];
        for (slot, vp) in window_vps.iter_mut().zip(vps.iter()).take(vps.len()) {
            *slot = vp.to_cols_array_2d();
        }
        let offset = window_index as u64 * self.spot_vp_stride;
        self.spot_vp_snapshots[window_index as usize]
            .queue_if_changed(
                uploads,
                buffers,
                self.spot_vp_buffer,
                offset,
                bytemuck::cast_slice(&window_vps),
            )
            .expect("failed to upload spot view-projection window");
    }
}
