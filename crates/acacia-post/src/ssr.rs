//! Screen-Space Reflections (SSR) feature. Computes reflections via
//! hierarchical-Z (HiZ) traversal of a min-depth screen-space pyramid, then
//! composites the result back into the HDR buffer.
//!
//! SSR is self-contained: it builds its OWN min-depth pyramid from
//! `depth_linear` in an SSR-owned `ssr_hiz` prepass (reusing the shared
//! `hiz_build.wgsl` shader and the `acacia-post::hiz` mip layout), so HiZ
//! traversal works whether or not the occlusion-culling `HiZBuildFeature` is
//! registered. If the pyramid is unavailable (degenerate viewport), the trace
//! shader falls back to a uniform linear march.

use std::sync::Arc;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::skybox::Skybox;
use acacia_render::{IblPrefilteredEnv, PREFILTER_MIP_COUNT};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::ssr_temporal::{SsrTemporalState, DISOCCLUSION_TOLERANCE};
use crate::SsrConfig;

/// Build-once GPU pipelines for the SSR compute and SSR-composite render passes.
///
/// Both pipelines (with their shader modules and bind group layouts) are created
/// on the first frame and reused thereafter; per-frame work is limited to the
/// uniform buffer, sampler, and bind groups. The SSR kernel selects its
/// `f16`/`f32` variant from the device, so the bundle is keyed on that variant.
struct SsrPipelines {
    ssr_layout: wgpu::BindGroupLayout,
    ssr_pipeline: wgpu::ComputePipeline,
    composite_layout: wgpu::BindGroupLayout,
    composite_pipeline: wgpu::RenderPipeline,
}

impl SsrPipelines {
    fn build(device: &wgpu::Device, supports_f16: bool) -> Self {
        let ssr_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssr_bgl"),
            entries: &[
                // binding 0: depth texture
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: normal texture
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 2: metallic_roughness texture
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 3: hdr texture
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 4: ssr_result (write-only storage)
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                // binding 5: SsrParams uniform
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // binding 6: env_cubemap (env-map fallback)
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 7: env_sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // binding 8: hiz_pyramid (SSR-owned, read-only)
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let ssr_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssr_layout"),
            bind_group_layouts: &[&ssr_layout],
            immediate_size: 0,
        });

        let ssr_source = crate::precision::with_precision_prelude(
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr.wgsl")),
            supports_f16,
        );
        let ssr_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssr_shader"),
            source: wgpu::ShaderSource::Wgsl(ssr_source.into()),
        });

        let ssr_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ssr_pipeline"),
            layout: Some(&ssr_pipeline_layout),
            module: &ssr_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssr_composite_bgl"),
            entries: &[
                // binding 0: ssr_result texture
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // binding 1: sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let composite_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ssr_composite_layout"),
                bind_group_layouts: &[&composite_layout],
                immediate_size: 0,
            });

        let composite_source =
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr_composite.wgsl"));
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssr_composite_shader"),
            source: wgpu::ShaderSource::Wgsl(composite_source.into()),
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ssr_composite_pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &composite_module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            ssr_layout,
            ssr_pipeline,
            composite_layout,
            composite_pipeline,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrParamsGpu {
    proj: [f32; 16],
    inv_proj: [f32; 16],
    inv_view: [f32; 16],
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSR shader needs the view matrix to transform them into the
    // view-space frame used by the screen-space ray march.
    view: [f32; 16],
    viewport_size: [f32; 2],
    max_steps: u32,
    thickness: f32,
    max_distance: f32,
    env_intensity: f32,
    // `prefilter_mip_count - 1`, used to scale roughness into the
    // prefiltered cube's mip range on miss. 0.0 collapses the shader to
    // mip 0 -- exactly the pre-IBL behavior -- which is what happens
    // when only a raw skybox cube is bound.
    env_mip_max: f32,
    // Number of mip levels in the bound HiZ pyramid. 0 disables HiZ
    // traversal and selects the linear-march fallback in the shader.
    hiz_mip_count: u32,
}

/// GPU-side uniform matching `HiZParams` in `shaders/post/hiz_build.wgsl`.
/// Padded to 32 bytes for uniform-buffer alignment. Mirrors the layout in
/// `acacia-post::hiz`; duplicated here so SSR owns its pyramid build without
/// depending on that module's private items.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrHiZParamsGpu {
    src_offset: u32,
    dst_offset: u32,
    src_dims: [u32; 2],
    dst_dims: [u32; 2],
    _pad: [u32; 2],
}

/// Number of HiZ mip levels for a viewport, capped to a sane maximum. Matches
/// `acacia-post::hiz::mip_level_count` (the `sample_hiz`/`hiz_build` layout).
fn ssr_hiz_mip_count(width: u32, height: u32) -> u32 {
    let max_dim = width.max(height);
    if max_dim == 0 {
        return 0;
    }
    let natural = (max_dim as f32).log2().floor() as u32 + 1;
    natural.min(SSR_HIZ_MAX_MIPS)
}

/// Dimensions of HiZ mip `level`: `max(base >> level, 1)`. Matches
/// `mip_dims`/`sample_hiz`.
fn ssr_hiz_mip_dims(width: u32, height: u32, level: u32) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

/// Element offset of mip `level` in the flat pyramid: summed element count of
/// preceding mips. Matches `mip_offset_elements`/`sample_hiz`.
fn ssr_hiz_mip_offset(width: u32, height: u32, level: u32) -> u32 {
    let mut offset = 0u32;
    for i in 0..level {
        let (w, h) = ssr_hiz_mip_dims(width, height, i);
        offset += w * h;
    }
    offset
}

/// Total flat-pyramid byte size for `levels` mips (4 bytes per f32 texel).
fn ssr_hiz_buffer_size(width: u32, height: u32, levels: u32) -> u64 {
    let mut total = 0u64;
    for level in 0..levels {
        let (w, h) = ssr_hiz_mip_dims(width, height, level);
        total += w as u64 * h as u64 * 4;
    }
    total
}

/// Cap on SSR HiZ mip levels. Matches the default `HiZConfig::max_mip_levels`.
const SSR_HIZ_MAX_MIPS: u32 = 10;

/// GPU-side uniform layout matching `SsrTemporalParams` in `ssr_temporal.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsrTemporalParamsGpu {
    view_proj: [f32; 16],
    inv_view_proj: [f32; 16],
    prev_view_proj: [f32; 16],
    inv_prev_view_proj: [f32; 16],
    viewport_size: [f32; 2],
    history_weight: f32,
    depth_reject: f32,
}

/// A non-filtering `Float` `texture_2d` bind-group-layout entry at `binding`,
/// for the four sampled inputs of the temporal-resolve pass.
fn sampled_tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// Record a dispatch that copies a `src` view into a same-`(width, height)`
/// storage `dst` view of `format` onto the supplied compute pass, using the
/// `shader` (a verbatim channel copy whose storage binding matches `format`).
///
/// Used to populate the persistent SSR history textures (resolved SSR ->
/// `ssr_history` via `ssr_history_copy.wgsl`, current depth -> `prev_depth` via
/// `ssao_history_copy.wgsl`). The copy writes only the persistent destination,
/// so folding it into the existing `ssr` passes never perturbs `ssr_result` or
/// the composite.
fn run_texture_copy(
    device: &wgpu::Device,
    pass: &mut wgpu::ComputePass<'_>,
    src: &wgpu::TextureView,
    dst: &wgpu::TextureView,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    shader_source: &str,
) {
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ssr_history_copy_bgl"),
        entries: &[
            sampled_tex_entry(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ssr_history_copy_bg"),
        layout: &bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(dst),
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ssr_history_copy_layout"),
        bind_group_layouts: &[&bind_group_layout],
        immediate_size: 0,
    });

    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ssr_history_copy_shader"),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_history_copy_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
}

fn active_camera_view_projection(world: &World) -> (Mat4, Mat4, Mat4, Mat4) {
    let mut selected: Option<(i32, Mat4, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((
            camera.priority,
            camera.projection_matrix(),
            camera.view_matrix(transform),
        ));
    });

    let (proj, view) = selected
        .map(|(_, p, v)| (p, v))
        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
    (proj, proj.inverse(), view.inverse(), view)
}

/// Build a neutral-grey 1x1x6 cubemap. Used as the env-map fallback when no
/// `Skybox` resource is in the world (or its cubemap handle is the
/// placeholder), so the SSR shader can always sample group-0 binding 6 even
/// when the scene has no skybox configured. The texture is tiny (24 bytes of
/// pixel data) and is rebuilt each frame the fallback is needed; SSR is the
/// only consumer, so caching it would only matter under measurable
/// allocator pressure.
fn create_default_env_cubemap(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ssr_default_env_cubemap"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // Neutral grey on every face: bright enough that fallback reflections are
    // visible without dominating the lighting, dim enough that they read as
    // an absence of a real reflection rather than a coloured stage prop.
    let grey: [u8; 4] = [128, 128, 128, 255];
    for face in 0..6 {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &grey,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

/// Create the shared bind group layout and the two compute pipelines (mip-0
/// seed from the depth texture, and 2x2 min downsample) for the SSR-owned HiZ
/// pyramid build. Reuses `shaders/post/hiz_build.wgsl` -- the same shader the
/// occlusion-culling `HiZBuildFeature` uses -- so the layout matches the
/// traversal indexing in `ssr.wgsl`.
fn build_ssr_hiz_pipelines(
    device: &wgpu::Device,
) -> (
    wgpu::BindGroupLayout,
    wgpu::ComputePipeline,
    wgpu::ComputePipeline,
) {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ssr_hiz_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ssr_hiz_layout"),
        bind_group_layouts: &[&layout],
        immediate_size: 0,
    });

    let shader_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/post/hiz_build.wgsl"));
    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ssr_hiz_shader"),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
    });

    let mip0_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_hiz_mip0"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_mip0"),
        compilation_options: Default::default(),
        cache: None,
    });

    let down_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("ssr_hiz_down"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_down"),
        compilation_options: Default::default(),
        cache: None,
    });

    (layout, mip0_pipeline, down_pipeline)
}

/// Screen-Space Reflections via hierarchical-Z traversal.
///
/// Creates three passes:
/// 1. `"ssr_hiz"` (compute): builds a min-depth HiZ pyramid from
///    `"depth_linear"` into the `"ssr_hiz_pyramid"` storage buffer, so SSR has
///    its own depth mip chain independent of occlusion culling.
/// 2. `"ssr"` (compute): HiZ-traverses the pyramid to find reflection hits,
///    writing an Rgba16Float `"ssr_result"` texture (RGB = reflected colour,
///    A = confidence/fade). Misses sample the env cubemap.
/// 3. `"ssr_composite"` (render): fullscreen pass that alpha-blends
///    `"ssr_result"` over the existing `"hdr"` colour buffer.
pub struct SsrFeature {
    config: SsrConfig,
    /// Build-once cache for the SSR compute + composite pipelines, shared by
    /// both per-frame execute closures. Keyed on the `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsrPipelines>>,
}

impl SsrFeature {
    pub fn new() -> Self {
        Self {
            config: SsrConfig::default(),
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: SsrConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
        }
    }
}

impl Default for SsrFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for SsrFeature {
    fn id(&self) -> &'static str {
        "acacia::ssr"
    }

    fn name(&self) -> &str {
        "Screen-Space Reflections"
    }

    fn description(&self) -> &str {
        "Computes screen-space reflections via hierarchical-Z depth traversal"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ssr_result".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let max_steps = self.config.max_steps;
        let thickness = self.config.thickness;
        let max_distance = self.config.max_distance;
        let history_weight = self.config.history_weight;

        // Temporal accumulation is opt-in via the `SsrTemporalState` resource.
        // When the resource is absent we emit exactly the legacy `ssr_hiz` ->
        // `ssr` -> `ssr_composite` graph, byte-identical to the non-temporal
        // pipeline — this is what keeps every existing single-frame test (and
        // the `snapshot_ssr` FNV digest) passing without any snapshot
        // regeneration.
        //
        // `has_state` gates history *population* (seeding next frame). It runs
        // even on the very first frame, but only writes the persistent history
        // textures, never `ssr_result`/`hdr`.
        //
        // `use_temporal` additionally gates the temporal-*resolve* pass, which
        // only runs when a valid prior-frame history exists at the current
        // viewport size. On the first frame (or after a resize) there is no
        // valid history, so the resolve is skipped and the composite consumes
        // `ssr_result` straight from the trace, exactly as before.
        let has_state = world.get_resource::<SsrTemporalState>().is_some();
        let use_temporal = world
            .get_resource::<SsrTemporalState>()
            .map(|state| {
                let bs = state.build_state();
                bs.has_history && bs.width == vp_width && bs.height == vp_height
            })
            .unwrap_or(false);

        // Name of the resolved-SSR texture the composite consumes (and that the
        // history copy snapshots for next frame): `ssr_result_temporal` when the
        // temporal resolve runs, otherwise `ssr_result` (the legacy input).
        let resolved_name = if use_temporal {
            "ssr_result_temporal"
        } else {
            "ssr_result"
        };

        // HiZ pyramid layout for this viewport. Shared by the build prepass
        // (which writes it) and the trace pass (which reports its level count
        // to the shader). `levels == 0` only for a degenerate viewport, in
        // which case the trace shader takes the linear-march fallback.
        let hiz_levels = ssr_hiz_mip_count(vp_width, vp_height);
        let hiz_buf_size = ssr_hiz_buffer_size(vp_width, vp_height, hiz_levels).max(4);

        // Pass 1: SSR HiZ build — min-depth pyramid from depth_linear. Owned by
        // SSR so HiZ traversal works without the occlusion-culling feature.
        graph.add_compute_pass("ssr_hiz", |b| {
            b.read("depth_linear");
            b.write_buffer("ssr_hiz_pyramid", wgpu::BufferUsages::STORAGE, hiz_buf_size);
            b.set_compute_execute(move |ctx, res| {
                if hiz_levels == 0 {
                    return;
                }
                let Some(depth_view) = res
                    .resource_names
                    .get("depth_linear")
                    .and_then(|&id| res.allocations.texture_handle(id))
                    .and_then(|h| res.textures.view(h).ok())
                else {
                    tracing::warn!("ssr_hiz: depth_linear unavailable");
                    return;
                };
                let Some(pyramid_buffer) = res
                    .resource_names
                    .get("ssr_hiz_pyramid")
                    .and_then(|&id| res.allocations.buffer_handle(id))
                    .and_then(|h| res.buffers.get(h).ok())
                else {
                    tracing::warn!("ssr_hiz: ssr_hiz_pyramid buffer not found");
                    return;
                };

                let device = res.gpu.device();
                let (layout, mip0_pipeline, down_pipeline) = build_ssr_hiz_pipelines(device);

                let mut bind_groups = Vec::with_capacity(hiz_levels as usize);
                for level in 0..hiz_levels {
                    let (dst_w, dst_h) = ssr_hiz_mip_dims(vp_width, vp_height, level);
                    let (src_w, src_h) = if level == 0 {
                        (dst_w, dst_h)
                    } else {
                        ssr_hiz_mip_dims(vp_width, vp_height, level - 1)
                    };
                    let params = SsrHiZParamsGpu {
                        src_offset: if level == 0 {
                            0
                        } else {
                            ssr_hiz_mip_offset(vp_width, vp_height, level - 1)
                        },
                        dst_offset: ssr_hiz_mip_offset(vp_width, vp_height, level),
                        src_dims: [src_w, src_h],
                        dst_dims: [dst_w, dst_h],
                        _pad: [0; 2],
                    };
                    let params_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("ssr_hiz_params"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("ssr_hiz_bg"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: params_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: pyramid_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(depth_view),
                            },
                        ],
                    });
                    bind_groups.push((bind_group, dst_w.div_ceil(8), dst_h.div_ceil(8)));
                }

                let pass = ctx.wgpu_pass();
                for (level, (bind_group, wg_x, wg_y)) in bind_groups.iter().enumerate() {
                    if level == 0 {
                        pass.set_pipeline(&mip0_pipeline);
                    } else if level == 1 {
                        pass.set_pipeline(&down_pipeline);
                    }
                    pass.set_bind_group(0, bind_group, &[]);
                    pass.dispatch_workgroups(*wg_x, *wg_y, 1);
                }

                tracing::trace!("ssr_hiz: built {hiz_levels} mips ({vp_width}x{vp_height})");
            });
        });

        // Pass 2: SSR compute — HiZ traversal to find reflection hits.
        let ssr_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssr", move |b| {
            b.read("depth_linear");
            b.read("normal");
            b.read("metallic_roughness");
            b.read_buffer("ssr_hiz_pyramid");
            // Note: hdr is accessed in the execute callback but NOT declared as
            // an explicit graph read.  Declaring it would create a cycle because
            // ssr_composite later overwrites hdr (write_color) which makes
            // ssr_composite the last writer — and the compile step would then
            // add an edge from ssr_composite back to this pass.  Ordering is
            // still correct: ssr_composite's implicit read-dep on hdr guarantees
            // it runs after deferred_lighting, and the ssr_result dependency
            // chains ssr -> ssr_composite.
            b.write_color("ssr_result", wgpu::TextureFormat::Rgba16Float);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("ssr: depth_linear resource not found");
                    return;
                };
                let Some(&normal_id) = res.resource_names.get("normal") else {
                    tracing::warn!("ssr: normal resource not found");
                    return;
                };
                let Some(&mr_id) = res.resource_names.get("metallic_roughness") else {
                    tracing::warn!("ssr: metallic_roughness resource not found");
                    return;
                };
                let Some(&hdr_id) = res.resource_names.get("hdr") else {
                    tracing::warn!("ssr: hdr resource not found");
                    return;
                };
                let Some(&ssr_id) = res.resource_names.get("ssr_result") else {
                    tracing::warn!("ssr: ssr_result resource not found");
                    return;
                };

                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("ssr: depth_linear texture handle missing");
                    return;
                };
                let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                    tracing::warn!("ssr: normal texture handle missing");
                    return;
                };
                let Some(mr_handle) = res.allocations.texture_handle(mr_id) else {
                    tracing::warn!("ssr: metallic_roughness texture handle missing");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("ssr: hdr texture handle missing");
                    return;
                };
                let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                    tracing::warn!("ssr: ssr_result texture handle missing");
                    return;
                };

                let Ok(depth_view) = res.textures.view(depth_handle) else {
                    tracing::warn!("ssr: depth_linear texture view failed");
                    return;
                };
                let Ok(normal_view) = res.textures.view(normal_handle) else {
                    tracing::warn!("ssr: normal texture view failed");
                    return;
                };
                let Ok(mr_view) = res.textures.view(mr_handle) else {
                    tracing::warn!("ssr: metallic_roughness texture view failed");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("ssr: hdr texture view failed");
                    return;
                };
                let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                    tracing::warn!("ssr: ssr_result texture view failed");
                    return;
                };

                // SSR-owned HiZ pyramid (built by the ssr_hiz prepass). Its
                // level count drives HiZ traversal in the shader; 0 selects the
                // linear-march fallback. Required by the bind group layout, so
                // a missing buffer is fatal for this dispatch.
                let Some(hiz_buffer) = res
                    .resource_names
                    .get("ssr_hiz_pyramid")
                    .and_then(|&id| res.allocations.buffer_handle(id))
                    .and_then(|h| res.buffers.get(h).ok())
                else {
                    tracing::warn!("ssr: ssr_hiz_pyramid buffer not found");
                    return;
                };
                let hiz_mip_count = hiz_levels;

                let device = res.gpu.device();
                let queue = res.gpu.queue();
                let (proj, inv_proj, inv_view, view) = active_camera_view_projection(world);

                // Resolve the env-map cubemap. Priority is:
                //   1. The IBL prefiltered specular cube (mip-mapped,
                //      roughness-driven sampling). This is the
                //      preferred source once IBL is set up.
                //   2. The scene's `Skybox` cubemap (raw, mip 0 only).
                //   3. A neutral-grey 1x1x6 fallback so the shader can
                //      always sample group-0 binding 6.
                let prefilter_res = world.get_resource::<IblPrefilteredEnv>();
                let skybox_state = world
                    .get_resource::<Skybox>()
                    .map(|s| (s.cubemap, s.intensity, s.enabled));
                let mut env_intensity = 1.0_f32;
                let mut env_mip_max = 0.0_f32;
                let fallback_texture;
                let env_view = if let Some(prefilter) = prefilter_res {
                    // Use the IBL prefilter cube directly. Its view
                    // already spans the full mip chain so
                    // `textureSampleLevel(view, sampler, dir, lod)`
                    // picks the right roughness band on the GPU side.
                    if let Some((_, intensity, _)) = skybox_state {
                        env_intensity = intensity;
                    }
                    env_mip_max = (PREFILTER_MIP_COUNT - 1) as f32;
                    prefilter.texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("ssr_env_prefilter_view"),
                        dimension: Some(wgpu::TextureViewDimension::Cube),
                        array_layer_count: Some(6),
                        ..Default::default()
                    })
                } else {
                    match skybox_state {
                        Some((handle, intensity, enabled))
                            if enabled
                                && handle != acacia_gpu::TextureHandle::PLACEHOLDER
                                && res.textures.texture(handle).is_ok() =>
                        {
                            env_intensity = intensity;
                            let texture = res.textures.texture(handle).unwrap();
                            texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("ssr_env_cubemap_view"),
                                dimension: Some(wgpu::TextureViewDimension::Cube),
                                array_layer_count: Some(6),
                                ..Default::default()
                            })
                        }
                        _ => {
                            fallback_texture = create_default_env_cubemap(device, queue);
                            fallback_texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("ssr_env_cubemap_default_view"),
                                dimension: Some(wgpu::TextureViewDimension::Cube),
                                array_layer_count: Some(6),
                                ..Default::default()
                            })
                        }
                    }
                };
                let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("ssr_env_sampler"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                });

                // Uniform buffer for SSR parameters.
                // WGSL uniform layout rounds struct size to 16-byte alignment:
                // mat4x4 * 4 (256) + vec2 (8) + u32 (4) + f32*3 (12)
                // + u32 hiz_mip_count (4) = 288 bytes.
                let params = SsrParamsGpu {
                    proj: proj.to_cols_array(),
                    inv_proj: inv_proj.to_cols_array(),
                    inv_view: inv_view.to_cols_array(),
                    view: view.to_cols_array(),
                    viewport_size: [vp_width as f32, vp_height as f32],
                    max_steps,
                    thickness,
                    max_distance,
                    env_intensity,
                    env_mip_max,
                    hiz_mip_count,
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("ssr_params_buffer"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                // Build (once) or fetch the cached SSR pipelines. The kernel
                // variant is the only pipeline determinant, so the bundle is
                // keyed on the device's f16 support.
                let pipelines = ssr_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsrPipelines::build(device, res.gpu.supports_f16()),
                );

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssr_bg"),
                    layout: &pipelines.ssr_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(depth_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(mr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(hdr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(ssr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: params_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&env_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::Sampler(&env_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: hiz_buffer.as_entire_binding(),
                        },
                    ],
                });

                let wg_x = vp_width.div_ceil(8);
                let wg_y = vp_height.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.ssr_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "ssr: dispatched {}x{} workgroups ({}x{} pixels)",
                    wg_x,
                    wg_y,
                    vp_width,
                    vp_height,
                );

                // First-frame / post-resize history population. When the
                // temporal state exists but no resolve pass runs (no valid prior
                // history), `ssr_result` IS the resolved SSR the composite
                // consumes, so snapshot it here into the persistent history. The
                // copy writes only the persistent textures, so `ssr_result` (and
                // thus the snapshot test) stays byte-identical. When the resolve
                // pass DOES run, it owns the snapshot instead (see below).
                if has_state && !use_temporal {
                    if let Some(state) = world.get_resource::<SsrTemporalState>() {
                        store_ssr_history(
                            state,
                            device,
                            ctx.wgpu_pass(),
                            ssr_view,
                            Some(depth_view),
                            proj * view,
                            vp_width,
                            vp_height,
                        );
                    }
                }
            });
        });

        // Pass 3: Temporal resolve (only with valid prior-frame history).
        // Reprojects last frame's resolved SSR via camera motion, blends it with
        // this frame's `ssr_result`, and rejects history on disocclusion. Writes
        // a full-res `ssr_result_temporal` that the composite then consumes. With
        // the resource absent or on the first frame this pass is skipped, so the
        // composite reads `ssr_result` directly (legacy, byte-identical).
        if use_temporal {
            graph.add_compute_pass("ssr_temporal", |b| {
                b.read("ssr_result");
                b.read("depth_linear");
                b.write_color("ssr_result_temporal", wgpu::TextureFormat::Rgba16Float);
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let Some(state) = world.get_resource::<SsrTemporalState>() else {
                        tracing::warn!("ssr_temporal: temporal state missing");
                        return;
                    };
                    let Some(&ssr_id) = res.resource_names.get("ssr_result") else {
                        tracing::warn!("ssr_temporal: ssr_result resource not found");
                        return;
                    };
                    let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                        tracing::warn!("ssr_temporal: depth_linear resource not found");
                        return;
                    };
                    let Some(&out_id) = res.resource_names.get("ssr_result_temporal") else {
                        tracing::warn!("ssr_temporal: ssr_result_temporal resource not found");
                        return;
                    };
                    let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                        tracing::warn!("ssr_temporal: ssr_result texture handle missing");
                        return;
                    };
                    let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                        tracing::warn!("ssr_temporal: depth_linear texture handle missing");
                        return;
                    };
                    let Some(out_handle) = res.allocations.texture_handle(out_id) else {
                        tracing::warn!("ssr_temporal: ssr_result_temporal texture handle missing");
                        return;
                    };
                    let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                        tracing::warn!("ssr_temporal: ssr_result texture view failed");
                        return;
                    };
                    let Ok(depth_view) = res.textures.view(depth_handle) else {
                        tracing::warn!("ssr_temporal: depth_linear texture view failed");
                        return;
                    };
                    let Ok(out_view) = res.textures.view(out_handle) else {
                        tracing::warn!("ssr_temporal: ssr_result_temporal texture view failed");
                        return;
                    };

                    let device = res.gpu.device();
                    let (ssr_history, prev_depth) = state.ensure_size(device, vp_width, vp_height);
                    let history_view =
                        ssr_history.create_view(&wgpu::TextureViewDescriptor::default());
                    let prev_depth_view =
                        prev_depth.create_view(&wgpu::TextureViewDescriptor::default());

                    let (proj, _inv_proj, _inv_view, view) = active_camera_view_projection(world);
                    let view_proj = proj * view;
                    let inv_view_proj = view_proj.inverse();
                    let prev_view_proj = state.prev_view_proj();
                    let inv_prev_view_proj = prev_view_proj.inverse();

                    let params = SsrTemporalParamsGpu {
                        view_proj: view_proj.to_cols_array(),
                        inv_view_proj: inv_view_proj.to_cols_array(),
                        prev_view_proj: prev_view_proj.to_cols_array(),
                        inv_prev_view_proj: inv_prev_view_proj.to_cols_array(),
                        viewport_size: [vp_width as f32, vp_height as f32],
                        history_weight,
                        depth_reject: DISOCCLUSION_TOLERANCE,
                    };
                    let uniform_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("ssr_temporal_params_buf"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        });

                    let bind_group_layout =
                        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some("ssr_temporal_bgl"),
                            entries: &[
                                sampled_tex_entry(0),
                                sampled_tex_entry(1),
                                sampled_tex_entry(2),
                                sampled_tex_entry(3),
                                wgpu::BindGroupLayoutEntry {
                                    binding: 4,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::StorageTexture {
                                        access: wgpu::StorageTextureAccess::WriteOnly,
                                        format: wgpu::TextureFormat::Rgba16Float,
                                        view_dimension: wgpu::TextureViewDimension::D2,
                                    },
                                    count: None,
                                },
                                wgpu::BindGroupLayoutEntry {
                                    binding: 5,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::Buffer {
                                        ty: wgpu::BufferBindingType::Uniform,
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                            ],
                        });

                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("ssr_temporal_bg"),
                        layout: &bind_group_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(ssr_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&history_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&prev_depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(&out_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: uniform_buffer.as_entire_binding(),
                            },
                        ],
                    });

                    let pipeline_layout =
                        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("ssr_temporal_layout"),
                            bind_group_layouts: &[&bind_group_layout],
                            immediate_size: 0,
                        });

                    let shader_source =
                        include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr_temporal.wgsl"));
                    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("ssr_temporal_shader"),
                        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                    });

                    let pipeline =
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some("ssr_temporal_pipeline"),
                            layout: Some(&pipeline_layout),
                            module: &shader_module,
                            entry_point: Some("cs_main"),
                            compilation_options: Default::default(),
                            cache: None,
                        });

                    let wg_x = vp_width.div_ceil(8);
                    let wg_y = vp_height.div_ceil(8);

                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(wg_x, wg_y, 1);

                    tracing::trace!(
                        "ssr_temporal: dispatched {}x{} workgroups ({}x{} pixels)",
                        wg_x,
                        wg_y,
                        vp_width,
                        vp_height,
                    );

                    // History population for next frame. This runs AFTER the
                    // resolve dispatch above (which already consumed last frame's
                    // `ssr_history`/`prev_depth`), so it is safe to overwrite them
                    // now: the just-resolved `ssr_result_temporal` (`out_view`)
                    // becomes the new `ssr_history`, and this frame's depth the
                    // new `prev_depth`. Both copies write only the persistent
                    // textures, never `ssr_result_temporal`/`hdr`.
                    store_ssr_history(
                        state,
                        device,
                        ctx.wgpu_pass(),
                        &out_view,
                        Some(depth_view),
                        view_proj,
                        vp_width,
                        vp_height,
                    );
                });
            });
        }

        // Pass 4: SSR composite — alpha blend the resolved SSR result into HDR.
        // Reads `ssr_result_temporal` when the temporal resolve ran, otherwise
        // `ssr_result` (legacy). The composite itself is unchanged aside from the
        // input name swap, so single-frame composite output stays byte-identical.
        let composite_cell = Arc::clone(&self.pipelines);
        graph.add_pass("ssr_composite", move |b| {
            b.read(resolved_name);
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
            b.set_execute(move |ctx, res| {
                let Some(&ssr_id) = res.resource_names.get(resolved_name) else {
                    tracing::warn!("ssr_composite: {resolved_name} resource not found");
                    return;
                };

                let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                    tracing::warn!("ssr_composite: {resolved_name} texture handle missing");
                    return;
                };

                let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                    tracing::warn!("ssr_composite: {resolved_name} texture view failed");
                    return;
                };

                let device = res.gpu.device();

                let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("ssr_composite_sampler"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                });

                // Reuse the cached bundle (built by the ssr pass, which runs
                // first in graph order). The composite pipeline has no variable
                // determinant, but it shares this feature's key.
                let pipelines = composite_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsrPipelines::build(device, res.gpu.supports_f16()),
                );

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssr_composite_bg"),
                    layout: &pipelines.composite_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(ssr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                    ],
                });

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.composite_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);

                tracing::trace!(
                    "ssr_composite: drew fullscreen triangle ({}x{})",
                    vp_width,
                    vp_height,
                );
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

/// Copy the resolved SSR (`resolved_view`, the texture the composite consumes)
/// into the persistent `ssr_history`, this frame's `depth_view` into
/// `prev_depth`, and record the current view-projection — seeding next frame's
/// reprojection.
///
/// Folded into whichever live compute pass produced the resolved SSR (the `ssr`
/// trace pass on the first frame, or the `ssr_temporal` resolve pass once
/// history exists), so it is never dead-eliminated. It runs AFTER that pass's
/// own dispatch, so on the temporal path it overwrites `ssr_history` only after
/// the resolve already consumed last frame's copy. Both copies write ONLY the
/// persistent textures, never `ssr_result`/`ssr_result_temporal`/`hdr`, so
/// single-frame output stays byte-identical.
#[allow(clippy::too_many_arguments)]
fn store_ssr_history(
    state: &SsrTemporalState,
    device: &wgpu::Device,
    pass: &mut wgpu::ComputePass<'_>,
    resolved_view: &wgpu::TextureView,
    depth_view: Option<&wgpu::TextureView>,
    view_proj: Mat4,
    vp_width: u32,
    vp_height: u32,
) {
    let (ssr_history, prev_depth) = state.ensure_size(device, vp_width, vp_height);

    // Resolved SSR -> ssr_history (Rgba16Float, full-res).
    let history_view = ssr_history.create_view(&wgpu::TextureViewDescriptor::default());
    run_texture_copy(
        device,
        pass,
        resolved_view,
        &history_view,
        vp_width,
        vp_height,
        wgpu::TextureFormat::Rgba16Float,
        include_str!(concat!(
            env!("OUT_DIR"),
            "/shaders/post/ssr_history_copy.wgsl"
        )),
    );

    // This frame's depth -> prev_depth (R32Float, full-res), reusing the SSAO
    // R32 copy shader.
    if let Some(depth_view) = depth_view {
        let prev_depth_view = prev_depth.create_view(&wgpu::TextureViewDescriptor::default());
        run_texture_copy(
            device,
            pass,
            depth_view,
            &prev_depth_view,
            vp_width,
            vp_height,
            wgpu::TextureFormat::R32Float,
            include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/post/ssao_history_copy.wgsl"
            )),
        );
    }

    state.record_history(view_proj);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;
    use acacia_render::feature::PipelineSlot;

    #[test]
    fn ssr_requires_correct_inputs() {
        let feature = SsrFeature::new();
        let requires = feature.requires();
        assert_eq!(requires.len(), 4);
        assert!(requires.contains(&PipelineSlot::Color("hdr".into())));
        assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
        assert!(requires.contains(&PipelineSlot::Color("normal".into())));
        assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
    }

    #[test]
    fn ssr_produces_ssr_result() {
        let feature = SsrFeature::new();
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("ssr_result".into())));
    }

    #[test]
    fn ssr_id_and_name() {
        let feature = SsrFeature::new();
        assert_eq!(feature.id(), "acacia::ssr");
        assert_eq!(feature.name(), "Screen-Space Reflections");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn ssr_params_gpu_layout_matches_shader() {
        // 4x mat4x4 (256) + vec2 (8) + u32 (4) + f32*3 (12) + u32 (4)
        // = 288 bytes, 16-byte aligned for std140 / WGSL uniform layout.
        // The trailing u32 hiz_mip_count replaces the former f32 padding,
        // keeping the struct size and vec4 alignment unchanged.
        assert_eq!(std::mem::size_of::<SsrParamsGpu>(), 288);
        assert_eq!(std::mem::size_of::<SsrParamsGpu>() % 16, 0);
    }

    /// Spec requirement: for a flat mirror with normal (0,0,-1) in view space,
    /// the reflected ray of view direction (0,0,-1) equals (0,0,1).
    #[test]
    fn ssr_ray_direction_flat_mirror() {
        let view_dir = glam::Vec3::new(0.0, 0.0, -1.0);
        let normal = glam::Vec3::new(0.0, 0.0, -1.0);
        // reflect(I, N) = I - 2 * dot(I, N) * N
        let reflected = view_dir - 2.0 * view_dir.dot(normal) * normal;
        let expected = glam::Vec3::new(0.0, 0.0, 1.0);
        assert!(
            (reflected - expected).length() < 1e-6,
            "expected {expected}, got {reflected}"
        );
    }

    #[test]
    fn ssr_builds_three_passes() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide the inputs that SSR reads
        graph.add_pass("deferred_lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });
        graph.add_pass("gbuffer", |b| {
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
        });

        let before = graph.pass_count();
        SsrFeature::new().build(&mut graph, &world);
        // ssr_hiz (pyramid build) + ssr (trace) + ssr_composite.
        assert_eq!(graph.pass_count(), before + 3);
    }

    #[test]
    fn ssr_appears_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // GBuffer writes normal + metallic_roughness
        graph.add_pass("gbuffer", |b| {
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        });

        // Depth copy
        graph.add_compute_pass("depth_copy", |b| {
            b.read("emissive");
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });

        // Deferred lighting writes HDR
        graph.add_pass("deferred_lighting", |b| {
            b.read("normal");
            b.read("metallic_roughness");
            b.read("depth_linear");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });

        // SSR
        SsrFeature::new().build(&mut graph, &world);

        // Terminal consumer reads hdr (after ssr_composite has written to it)
        graph.add_pass("tonemap", |b| {
            b.read("hdr");
            b.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("ldr");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(names.contains(&"ssr_hiz"));
        assert!(names.contains(&"ssr"));
        assert!(names.contains(&"ssr_composite"));

        // Verify ordering: deferred_lighting before ssr, depth_copy -> ssr_hiz
        // -> ssr -> ssr_composite.
        let dl_pos = names
            .iter()
            .position(|&n| n == "deferred_lighting")
            .unwrap();
        let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
        let hiz_pos = names.iter().position(|&n| n == "ssr_hiz").unwrap();
        let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
        let comp_pos = names.iter().position(|&n| n == "ssr_composite").unwrap();
        assert!(dl_pos < ssr_pos, "deferred_lighting must come before ssr");
        assert!(dc_pos < hiz_pos, "depth_copy must come before ssr_hiz");
        assert!(hiz_pos < ssr_pos, "ssr_hiz must come before ssr");
        assert!(ssr_pos < comp_pos, "ssr must come before ssr_composite");
    }
}
