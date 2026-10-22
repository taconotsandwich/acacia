use super::*;
use crate::retarget::PipelineTarget;
use acacia_shader::{ShaderError, ShaderLibrary};

/// ECS resource holding the deferred lighting fullscreen pipeline.
///
/// Four pipeline variants are compiled at construction so the runtime can
/// pick the right one based on (shadows_present, ibl_present). Each
/// variant is built with a `lighting.wgsl` preprocessed under the
/// matching combination of `HAS_SHADOWS` and `HAS_IBL` defines.
pub struct DeferredLightingPipelineRes {
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// `None` when the device lacks `CUBE_ARRAY_TEXTURES` /
    /// `COMPARISON_SAMPLERS` (e.g. iOS Simulator); point-light shadows degrade
    /// to no-shadow lighting and this falls back to `pipeline`.
    pub shadow_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Pipeline used when IBL resources are bound but no shadow atlas is
    /// present. Group 2 is empty when shadows are absent; IBL uses group 3.
    pub ibl_pipeline: acacia_gpu::api::RenderPipeline,
    /// Pipeline used when both shadows and IBL are present. `None` under the
    /// same capability gate as `shadow_pipeline`; falls back to `ibl_pipeline`.
    pub shadow_ibl_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    pub scene_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub gbuffer_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// `None` when shadow lighting variants are unsupported (same gate as
    /// `shadow_pipeline`). The layout declares a Comparison sampler + CubeArray
    /// texture, which fail validation on capability-limited devices.
    pub shadow_bg_layout: Option<acacia_gpu::api::BindGroupLayout>,
    pub ibl_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Empty shadow slot for the IBL-only variant.
    pub empty_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub empty_bg: acacia_gpu::api::BindGroup,
    /// The targets the pipelines above draw into.
    pub target: PipelineTarget,
    /// The IBL parameters the IBL variants read.
    pub(crate) ibl_params: acacia_gpu::StreamedBuffer,
}

impl Resource for DeferredLightingPipelineRes {}

impl DeferredLightingPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        // The `HAS_SHADOWS` lighting variants sample a `texture_depth_cube_array`
        // with a comparison sampler. On devices that lack those downlevel
        // capabilities (iOS Simulator, some low-end GPUs) the shadow shader
        // modules, bind-group layout, and pipelines all fail validation, so we
        // skip building them entirely and render point lights without shadows.
        let shadows_supported = gpu.supports_cube_array_shadows();
        let gbuffer_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("gbuffer_textures"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 3: emissive gbuffer texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // Full-precision NDC depth, copied from the depth attachment.
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 9,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: false,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 4: gbuffer sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 5: the single-sampled depth, which positions
                    // each pixel
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Depth,
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            })?;

        let shader_package = crate::shader_package::fixed(shaders, "pbr_deferred_lighting")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("deferred_lighting_shader"),
            package: &shader_package,
        })?;

        let mut ibl_defines = BTreeSet::new();
        ibl_defines.insert("HAS_IBL".to_string());
        let ibl_package =
            crate::shader_package::variant(shaders, "pbr_deferred_lighting", ibl_defines)?;
        let ibl_shader_module =
            gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("deferred_lighting_ibl_shader"),
                package: &ibl_package,
            })?;

        let shadow_bg_layout = if shadows_supported {
            Some(
                gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                    label: Some("shadow_data"),
                    entries: &[
                        // binding 0: 2D shadow atlas (locals + fallback cascades)
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Texture {
                                sample_type: acacia_gpu::api::TextureSampleType::Depth,
                                view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Sampler(
                                acacia_gpu::api::SamplerBindingType::Comparison,
                            ),
                            count: None,
                        },
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Buffer {
                                ty: acacia_gpu::api::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        // binding 3: directional cascade depth array (multiview
                        // path). Bound to a 1-layer dummy on the fallback path so
                        // the single lit pipeline layout is always satisfied;
                        // `ShadowUniforms.use_cascade_array` gates its use.
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Texture {
                                sample_type: acacia_gpu::api::TextureSampleType::Depth,
                                view_dimension: acacia_gpu::api::TextureViewDimension::D2Array,
                                multisampled: false,
                            },
                            count: None,
                        },
                        // binding 4: point-light depth cube-array (multiview
                        // path). Bound to a 6-layer 1x1 dummy on the fallback path
                        // so the single lit pipeline layout is always satisfied;
                        // `ShadowUniforms.use_point_cube_array` gates its use.
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Texture {
                                sample_type: acacia_gpu::api::TextureSampleType::Depth,
                                view_dimension: acacia_gpu::api::TextureViewDimension::CubeArray,
                                multisampled: false,
                            },
                            count: None,
                        },
                        // binding 5: spot-light depth 2D-array (multiview path).
                        // Bound to a 1-layer 1x1 dummy on the fallback path so the
                        // single lit pipeline layout is always satisfied;
                        // `ShadowUniforms.use_spot_array` gates its use.
                        acacia_gpu::api::BindGroupLayoutEntry {
                            binding: 5,
                            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                            ty: acacia_gpu::api::BindingType::Texture {
                                sample_type: acacia_gpu::api::TextureSampleType::Depth,
                                view_dimension: acacia_gpu::api::TextureViewDimension::D2Array,
                                multisampled: false,
                            },
                            count: None,
                        },
                    ],
                })?,
            )
        } else {
            None
        };

        // IBL bind group layout (group 3 in lighting.wgsl when HAS_IBL):
        //   0: prefilter cube texture (filterable Float, Cube)
        //   1: prefilter sampler (filtering)
        //   2: brdf LUT texture (filterable Float, 2D)
        //   3: brdf LUT sampler (filtering)
        //   4: IblParams uniform
        //   5: diffuse irradiance cube texture (filterable Float, Cube)
        //   6: irradiance sampler (filtering)
        let ibl_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("deferred_lighting_ibl"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::Cube,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::Cube,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            })?;

        // IBL remains at group 3 when the shadow group at 2 is empty.
        let empty_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("deferred_lighting_empty"),
                entries: &[],
            })?;
        let empty_bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("deferred_lighting_empty_bg"),
            layout: &empty_bg_layout,
            entries: &[],
        })?;

        let scene_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("deferred_scene"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;

        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("deferred_lighting_pipeline"),
                bind_group_layouts: &[Some(&gbuffer_bg_layout), Some(&scene_bg_layout)],
                immediate_size: 0,
            })?;

        // No-shadow IBL reserves only the shadow slot at group 2.
        let ibl_pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("deferred_lighting_ibl_pipeline"),
                bind_group_layouts: &[
                    Some(&gbuffer_bg_layout),
                    Some(&scene_bg_layout),
                    Some(&empty_bg_layout),
                    Some(&ibl_bg_layout),
                ],
                immediate_size: 0,
            })?;

        let pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting",
            &pipeline_layout,
            &shader_module,
            hdr_format,
            depth_format,
            sample_count,
        )?;
        let ibl_pipeline = Self::create_pipeline(
            gpu,
            "deferred_lighting_ibl",
            &ibl_pipeline_layout,
            &ibl_shader_module,
            hdr_format,
            depth_format,
            sample_count,
        )?;

        // The two `HAS_SHADOWS` variants (shadow + shadow_ibl) are only built
        // when the device supports cube-array shadow sampling. Their shader
        // modules, pipeline layouts (which bind `shadow_bg_layout` at group 2),
        // and pipelines all live here so capability-limited devices skip them
        // and `shadow_pipeline` / `shadow_ibl_pipeline` stay `None`.
        let (shadow_pipeline, shadow_ibl_pipeline) = if let Some(shadow_bg_layout) =
            shadow_bg_layout.as_ref()
        {
            let mut shadow_defines = BTreeSet::new();
            shadow_defines.insert("HAS_SHADOWS".to_string());
            let shadow_package =
                crate::shader_package::variant(shaders, "pbr_deferred_lighting", shadow_defines)?;
            let shadow_shader_module =
                gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("deferred_lighting_shadow_shader"),
                    package: &shadow_package,
                })?;

            let mut shadow_ibl_defines = BTreeSet::new();
            shadow_ibl_defines.insert("HAS_SHADOWS".to_string());
            shadow_ibl_defines.insert("HAS_IBL".to_string());
            let shadow_ibl_package = crate::shader_package::variant(
                shaders,
                "pbr_deferred_lighting",
                shadow_ibl_defines,
            )?;
            let shadow_ibl_shader_module =
                gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("deferred_lighting_shadow_ibl_shader"),
                    package: &shadow_ibl_package,
                })?;

            let shadow_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("deferred_lighting_shadow_pipeline"),
                    bind_group_layouts: &[
                        Some(&gbuffer_bg_layout),
                        Some(&scene_bg_layout),
                        Some(shadow_bg_layout),
                    ],
                    immediate_size: 0,
                })?;

            // Shadows and IBL occupy groups 2 and 3.
            let shadow_ibl_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("deferred_lighting_shadow_ibl_pipeline"),
                    bind_group_layouts: &[
                        Some(&gbuffer_bg_layout),
                        Some(&scene_bg_layout),
                        Some(shadow_bg_layout),
                        Some(&ibl_bg_layout),
                    ],
                    immediate_size: 0,
                })?;

            let shadow_pipeline = Self::create_pipeline(
                gpu,
                "deferred_lighting_shadow",
                &shadow_pipeline_layout,
                &shadow_shader_module,
                hdr_format,
                depth_format,
                sample_count,
            )?;
            let shadow_ibl_pipeline = Self::create_pipeline(
                gpu,
                "deferred_lighting_shadow_ibl",
                &shadow_ibl_pipeline_layout,
                &shadow_ibl_shader_module,
                hdr_format,
                depth_format,
                sample_count,
            )?;
            (Some(shadow_pipeline), Some(shadow_ibl_pipeline))
        } else {
            (None, None)
        };

        Ok(Self {
            pipeline,
            shadow_pipeline,
            ibl_pipeline,
            shadow_ibl_pipeline,
            scene_bg_layout,
            gbuffer_bg_layout,
            shadow_bg_layout,
            ibl_bg_layout,
            empty_bg_layout,
            empty_bg,
            target: PipelineTarget::of(target_settings),
            ibl_params: acacia_gpu::StreamedBuffer::new(
                "ibl_params",
                acacia_gpu::api::BufferUsages::UNIFORM,
            ),
        })
    }

    fn create_pipeline(
        gpu: &GpuDevice,
        label: &'static str,
        layout: &acacia_gpu::api::PipelineLayout,
        shader_module: &acacia_gpu::api::ShaderModule,
        hdr_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: acacia_gpu::api::VertexState {
                module: shader_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: shader_module,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_gpu::api::ColorTargetState {
                    format: hdr_format,
                    blend: None,
                    write_mask: acacia_gpu::api::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            // Single-sampled, the pass samples the depth it would test
            // against, so it attaches none and discards the far plane.
            depth_stencil: (sample_count > 1).then(|| lighting_depth_stencil(depth_format)),
            // The pass draws into `hdr` at the sample count of the depth the
            // gbuffer pass writes. Each pixel is shaded once, from the
            // resolved gbuffer, into the samples its geometry covers.
            multisample: acacia_gpu::api::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Depth state for the multisampled lighting pipelines. The fullscreen
/// triangle lies on the far plane, so Greater passes only for the samples the
/// gbuffer pass wrote a closer depth to; elsewhere the gbuffer holds the
/// camera's clear, which is no surface.
pub(super) fn lighting_depth_stencil(
    depth_format: acacia_gpu::api::TextureFormat,
) -> acacia_gpu::api::DepthStencilState {
    acacia_gpu::api::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_gpu::api::CompareFunction::Greater),
        stencil: acacia_gpu::api::StencilState::default(),
        bias: acacia_gpu::api::DepthBiasState::default(),
    }
}

// Compile-time size assertion (must match WGSL layout: 176 bytes).
// 96-byte metallic-roughness core + a 80-byte reserved lobe block (five 16-byte
// std140 slots). Growing this in lockstep with `pbr/gbuffer.wgsl` keeps the
// deferred output byte-identical because the appended bytes are all zero.
const _: () = assert!(std::mem::size_of::<PbrMaterialUniforms>() == 176);
