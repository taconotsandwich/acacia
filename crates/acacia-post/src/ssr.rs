//! Screen-Space Reflections (SSR) feature. Computes reflections via
//! hierarchical ray marching in screen space, then composites the result
//! back into the HDR buffer.

use std::sync::Arc;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_light::{IblPrefilteredEnv, PREFILTER_MIP_COUNT};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::skybox::Skybox;
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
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
            ],
        });

        let ssr_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssr_layout"),
            bind_group_layouts: &[&ssr_layout],
            immediate_size: 0,
        });

        let ssr_source = crate::precision::with_precision_prelude(
            include_str!("../../../shaders/post/ssr.wgsl"),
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

        let composite_source = include_str!("../../../shaders/post/ssr_composite.wgsl");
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
    _padding: f32,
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

/// Screen-Space Reflections via hierarchical ray marching.
///
/// Creates two passes:
/// 1. `"ssr"` (compute): ray-marches depth buffer to find reflection hits,
///    writing an Rgba16Float `"ssr_result"` texture (RGB = reflected colour,
///    A = confidence/fade).
/// 2. `"ssr_composite"` (render): fullscreen pass that alpha-blends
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
        "Computes screen-space reflections via hierarchical ray marching"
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

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let max_steps = self.config.max_steps;
        let thickness = self.config.thickness;
        let max_distance = self.config.max_distance;

        // Pass 1: SSR compute — ray march to find reflection hits.
        let ssr_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssr", move |b| {
            b.read("depth_linear");
            b.read("normal");
            b.read("metallic_roughness");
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
                // mat4x4 * 4 (256) + vec2 (8) + u32 (4) + f32 * 4 (16)
                // + padding f32 (4) = 288 bytes.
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
                    _padding: 0.0,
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
            });
        });

        // Pass 2: SSR composite — alpha blend SSR result into HDR.
        let composite_cell = Arc::clone(&self.pipelines);
        graph.add_pass("ssr_composite", move |b| {
            b.read("ssr_result");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
            b.set_execute_with_world(move |ctx, _world, res| {
                let Some(&ssr_id) = res.resource_names.get("ssr_result") else {
                    tracing::warn!("ssr_composite: ssr_result resource not found");
                    return;
                };

                let Some(ssr_handle) = res.allocations.texture_handle(ssr_id) else {
                    tracing::warn!("ssr_composite: ssr_result texture handle missing");
                    return;
                };

                let Ok(ssr_view) = res.textures.view(ssr_handle) else {
                    tracing::warn!("ssr_composite: ssr_result texture view failed");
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
        // 4x mat4x4 (256) + vec2 (8) + u32 (4) + f32*4 (16) + padding f32 (4)
        // = 288 bytes, 16-byte aligned for std140 / WGSL uniform layout.
        // The env_mip_max field replaces one of the original padding f32s,
        // and a single trailing f32 padding keeps the struct vec4-aligned.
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
    fn ssr_builds_two_passes() {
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
        assert_eq!(graph.pass_count(), before + 2);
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
        assert!(names.contains(&"ssr"));
        assert!(names.contains(&"ssr_composite"));

        // Verify ordering: deferred_lighting before ssr, ssr before ssr_composite
        let dl_pos = names
            .iter()
            .position(|&n| n == "deferred_lighting")
            .unwrap();
        let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
        let comp_pos = names.iter().position(|&n| n == "ssr_composite").unwrap();
        assert!(dl_pos < ssr_pos, "deferred_lighting must come before ssr");
        assert!(ssr_pos < comp_pos, "ssr must come before ssr_composite");
    }
}
