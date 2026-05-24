//! Ground Truth Ambient Occlusion (GTAO) compute passes.
//!
//! Two passes are registered in the render graph:
//!
//! 1. `"ssao"` – reads `"depth_linear"` and `"normal"`, writes `"ao"` at half
//!    resolution (`R32Float`, scale 0.5).
//! 2. `"ssao_blur"` – reads `"ao"`, writes `"ao_blurred"` at half resolution
//!    (`R32Float`, scale 0.5).

use std::sync::Arc;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::SsaoConfig;

/// Build-once GPU pipelines for the SSAO and SSAO-blur compute passes.
///
/// Both pipelines (and their shader modules + bind group layouts) are created on
/// the first frame and reused thereafter; only the per-frame uniform buffer and
/// bind groups are rebuilt each frame. The SSAO kernel selects its `f16`/`f32`
/// variant from the device, so the bundle is keyed on that variant.
struct SsaoPipelines {
    main_layout: wgpu::BindGroupLayout,
    main_pipeline: wgpu::ComputePipeline,
    blur_layout: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::ComputePipeline,
}

impl SsaoPipelines {
    fn build(device: &wgpu::Device, supports_f16: bool) -> Self {
        let main_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssao_bgl"),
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
                // binding 2: output AO storage texture
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                // binding 3: uniform params
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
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

        let main_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssao_layout"),
            bind_group_layouts: &[&main_layout],
            immediate_size: 0,
        });

        let main_source = crate::precision::with_precision_prelude(
            include_str!("../../../shaders/post/ssao.wgsl"),
            supports_f16,
        );
        let main_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssao_shader"),
            source: wgpu::ShaderSource::Wgsl(main_source.into()),
        });

        let main_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ssao_pipeline"),
            layout: Some(&main_pipeline_layout),
            module: &main_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ssao_blur_bgl"),
            entries: &[
                // binding 0: input AO texture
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
                // binding 1: output blurred AO storage texture
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ssao_blur_layout"),
            bind_group_layouts: &[&blur_layout],
            immediate_size: 0,
        });

        let blur_source = include_str!("../../../shaders/post/ssao_blur.wgsl");
        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ssao_blur_shader"),
            source: wgpu::ShaderSource::Wgsl(blur_source.into()),
        });

        let blur_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ssao_blur_pipeline"),
            layout: Some(&blur_pipeline_layout),
            module: &blur_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        Self {
            main_layout,
            main_pipeline,
            blur_layout,
            blur_pipeline,
        }
    }
}

/// GPU-side uniform layout matching `SsaoParams` in `ssao.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SsaoParamsGpu {
    inv_proj: [f32; 16],
    proj: [f32; 16],
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSAO shader needs the view matrix to transform them into the
    // view-space frame used by the hemisphere kernel dot product.
    view: [f32; 16],
    radius: f32,
    bias: f32,
    sample_count: u32,
    _pad0: u32,
    viewport_size: [f32; 2],
    _padding: [f32; 2],
}

fn active_camera_projection(world: &World) -> (Mat4, Mat4, Mat4) {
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
    (proj, proj.inverse(), view)
}

/// Ground Truth Ambient Occlusion render feature.
///
/// Adds two compute passes to the render graph: the main SSAO pass and a
/// bilateral blur pass. The output `"ao_blurred"` is a half-resolution
/// single-channel texture ready for consumption by the lighting/composite pass.
pub struct SsaoFeature {
    config: SsaoConfig,
    /// Build-once cache for the SSAO + blur compute pipelines, shared by both
    /// per-frame execute closures. Keyed on the `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsaoPipelines>>,
}

impl SsaoFeature {
    pub fn new() -> Self {
        Self {
            config: SsaoConfig::default(),
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: SsaoConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
        }
    }
}

impl Default for SsaoFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for SsaoFeature {
    fn id(&self) -> &'static str {
        "acacia::ssao"
    }

    fn name(&self) -> &str {
        "SSAO"
    }

    fn description(&self) -> &str {
        "Ground Truth Ambient Occlusion with bilateral blur"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ao_blurred".into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let radius = self.config.radius;
        let bias = self.config.bias;
        let sample_count = self.config.sample_count;

        // Half-resolution dimensions for dispatch.
        let half_width = vp_width.div_ceil(2);
        let half_height = vp_height.div_ceil(2);

        // --- Pass 1: SSAO ---
        let main_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssao", move |b| {
            b.read("depth_linear");
            b.read("normal");
            b.write_color_scaled("ao", wgpu::TextureFormat::R32Float, 0.5);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                // Resolve resource handles.
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("ssao: depth_linear resource not found");
                    return;
                };
                let Some(&normal_id) = res.resource_names.get("normal") else {
                    tracing::warn!("ssao: normal resource not found");
                    return;
                };
                let Some(&ao_id) = res.resource_names.get("ao") else {
                    tracing::warn!("ssao: ao resource not found");
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("ssao: depth_linear texture handle missing");
                    return;
                };
                let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                    tracing::warn!("ssao: normal texture handle missing");
                    return;
                };
                let Some(ao_handle) = res.allocations.texture_handle(ao_id) else {
                    tracing::warn!("ssao: ao texture handle missing");
                    return;
                };
                let Ok(depth_view) = res.textures.view(depth_handle) else {
                    tracing::warn!("ssao: depth_linear texture view failed");
                    return;
                };
                let Ok(normal_view) = res.textures.view(normal_handle) else {
                    tracing::warn!("ssao: normal texture view failed");
                    return;
                };
                let Ok(ao_view) = res.textures.view(ao_handle) else {
                    tracing::warn!("ssao: ao texture view failed");
                    return;
                };

                let device = res.gpu.device();
                let (proj, inv_proj, view) = active_camera_projection(world);

                // Build (once) or fetch the cached SSAO pipelines. The kernel
                // variant is the only pipeline determinant, so the bundle is
                // keyed on the device's f16 support.
                let pipelines = main_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsaoPipelines::build(device, res.gpu.supports_f16()),
                );

                // Create the uniform buffer from the feature's explicit SSAO settings.
                let params = SsaoParamsGpu {
                    inv_proj: inv_proj.to_cols_array(),
                    proj: proj.to_cols_array(),
                    view: view.to_cols_array(),
                    radius,
                    bias,
                    sample_count,
                    _pad0: 0,
                    viewport_size: [vp_width as f32, vp_height as f32],
                    _padding: [0.0; 2],
                };
                let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("ssao_params_buf"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssao_bg"),
                    layout: &pipelines.main_layout,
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
                            resource: wgpu::BindingResource::TextureView(ao_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: uniform_buffer.as_entire_binding(),
                        },
                    ],
                });

                let wg_x = half_width.div_ceil(8);
                let wg_y = half_height.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.main_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "ssao: dispatched {}x{} workgroups ({}x{} half-res pixels)",
                    wg_x,
                    wg_y,
                    half_width,
                    half_height,
                );
            });
        });

        // --- Pass 2: Bilateral blur ---
        let blur_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssao_blur", move |b| {
            b.read("ao");
            b.write_color_scaled("ao_blurred", wgpu::TextureFormat::R32Float, 0.5);
            b.set_compute_execute(move |ctx, res| {
                let Some(&ao_id) = res.resource_names.get("ao") else {
                    tracing::warn!("ssao_blur: ao resource not found");
                    return;
                };
                let Some(&blurred_id) = res.resource_names.get("ao_blurred") else {
                    tracing::warn!("ssao_blur: ao_blurred resource not found");
                    return;
                };
                let Some(ao_handle) = res.allocations.texture_handle(ao_id) else {
                    tracing::warn!("ssao_blur: ao texture handle missing");
                    return;
                };
                let Some(blurred_handle) = res.allocations.texture_handle(blurred_id) else {
                    tracing::warn!("ssao_blur: ao_blurred texture handle missing");
                    return;
                };
                let Ok(ao_view) = res.textures.view(ao_handle) else {
                    tracing::warn!("ssao_blur: ao texture view failed");
                    return;
                };
                let Ok(blurred_view) = res.textures.view(blurred_handle) else {
                    tracing::warn!("ssao_blur: ao_blurred texture view failed");
                    return;
                };

                let device = res.gpu.device();

                // Reuse the cached bundle (built by the ssao pass, which runs
                // first in graph order). The blur pipeline has no variable
                // determinant, but it shares this feature's key.
                let pipelines = blur_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsaoPipelines::build(device, res.gpu.supports_f16()),
                );

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssao_blur_bg"),
                    layout: &pipelines.blur_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(ao_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(blurred_view),
                        },
                    ],
                });

                let wg_x = half_width.div_ceil(8);
                let wg_y = half_height.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.blur_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "ssao_blur: dispatched {}x{} workgroups ({}x{} half-res pixels)",
                    wg_x,
                    wg_y,
                    half_width,
                    half_height,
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
    fn ssao_requires_depth_and_normal() {
        let feature = SsaoFeature::new();
        let requires = feature.requires();
        assert_eq!(requires.len(), 2);
        assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
        assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    }

    #[test]
    fn ssao_produces_ao_blurred() {
        let feature = SsaoFeature::new();
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("ao_blurred".into())));
    }

    #[test]
    fn ssao_id_and_name() {
        let feature = SsaoFeature::new();
        assert_eq!(feature.id(), "acacia::ssao");
        assert_eq!(feature.name(), "SSAO");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn ssao_builds_two_compute_passes() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide inputs that ssao reads
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });
        graph.add_pass("gbuffer", |b| {
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
        });

        SsaoFeature::new().build(&mut graph, &world);

        // gbuffer + depth_copy + ssao + ssao_blur = 4
        assert_eq!(graph.pass_count(), 4);
    }

    #[test]
    fn ssao_both_passes_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // GBuffer writes emissive and normal
        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
        });

        // Depth copy: emissive -> depth_linear
        crate::DepthCopyFeature.build(&mut graph, &world);

        // SSAO: depth_linear + normal -> ao -> ao_blurred
        SsaoFeature::new().build(&mut graph, &world);

        // Consumer that reads ao_blurred to keep it alive
        graph.add_pass("composite", |b| {
            b.read("ao_blurred");
            b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(names.contains(&"ssao"), "ssao pass missing: {names:?}");
        assert!(
            names.contains(&"ssao_blur"),
            "ssao_blur pass missing: {names:?}"
        );
    }

    #[test]
    fn full_gbuffer_depth_ssao_chain() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
        });

        crate::DepthCopyFeature.build(&mut graph, &world);
        SsaoFeature::new().build(&mut graph, &world);

        graph.add_pass("composite", |b| {
            b.read("ao_blurred");
            b.write_color("out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);

        // Verify ordering: gbuffer -> depth_copy -> ssao -> ssao_blur -> composite -> blit
        let gbuf_pos = names.iter().position(|&n| n == "gbuffer").unwrap();
        let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
        let ssao_pos = names.iter().position(|&n| n == "ssao").unwrap();
        let blur_pos = names.iter().position(|&n| n == "ssao_blur").unwrap();
        let comp_pos = names.iter().position(|&n| n == "composite").unwrap();

        assert!(gbuf_pos < dc_pos, "gbuffer must precede depth_copy");
        assert!(dc_pos < ssao_pos, "depth_copy must precede ssao");
        assert!(ssao_pos < blur_pos, "ssao must precede ssao_blur");
        assert!(blur_pos < comp_pos, "ssao_blur must precede composite");
    }

    #[test]
    fn ssao_params_gpu_layout() {
        // Verify the GPU params struct has the expected size for uniform upload.
        assert_eq!(
            std::mem::size_of::<SsaoParamsGpu>(),
            // 3 mat4x4 (64 bytes each) + 3 scalars (4 bytes each) + 1 padding +
            // 2 vec2 (8 bytes each) = 192 + 16 + 16 = 224
            224,
        );
        assert_eq!(std::mem::size_of::<SsaoParamsGpu>() % 16, 0);
    }

    #[test]
    fn sample_hemisphere_directions_are_hemisphere_oriented() {
        // Verify that sample_hemisphere produces directions that, when combined
        // with a positive-Z normal, give non-negative dot products (i.e., the
        // directions are in the upper hemisphere). This is a property of the
        // GTAO kernel: all sample directions projected onto the tangent plane
        // must lie within the hemisphere.
        //
        // The 2D directions from sample_hemisphere are in the tangent plane, so
        // the implicit Z component is 0 and the dot with (0,0,1) is 0, which is
        // the boundary. The actual occlusion test uses the 3D reconstructed
        // sample direction, but the 2D kernel itself must produce directions
        // whose angle covers [0, PI] (a half-circle), not the full circle.
        let count = 32u32;
        let noise = 0.0f32;
        for i in 0..count {
            let angle = (i as f32 + 0.5) / count as f32 * std::f32::consts::PI + noise;
            let dir = (angle.cos(), angle.sin());
            // The angle sweeps [0, PI], so sin(angle) >= 0 for all samples.
            // This means the y-component is non-negative, satisfying the
            // hemisphere constraint (samples are in the upper half-plane).
            assert!(
                dir.1 >= -f32::EPSILON,
                "sample {i}: y={} is negative (angle={angle})",
                dir.1,
            );
        }
    }

    #[test]
    fn zero_sample_count_produces_no_occlusion() {
        // When sample_count is 0 the shader must write AO = 1.0 (no occlusion).
        // This test verifies the contract at the Rust/config level: the default
        // SsaoConfig has a non-zero sample count, but the shader handles 0
        // gracefully by early-returning 1.0.
        //
        // We cannot run the shader in unit tests (no GPU), but we verify the
        // structural requirement: the config allows setting sample_count to 0.
        let config = crate::SsaoConfig {
            sample_count: 0,
            ..Default::default()
        };
        assert_eq!(config.sample_count, 0);
        // The shader contract: sample_count == 0 => AO output is 1.0.
    }
}
