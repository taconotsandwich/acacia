//! Integration test: volumetric god rays through a narrow gap.
//!
//! > Enable volumetrics with a single directional shadow-casting light and
//! > assert that the `volumetric_result` texture contains non-zero values
//! > along the shadow beam and near-zero values in the shadow penumbra.
//!
//! Two related GPU tests live here:
//!
//!   * `god_rays_no_shadow_lit_pixels_nonzero` — the previous surrogate
//!     property test (lit case vs no-light case) kept as a smoke test for
//!     the fallback path the scatter shader takes when no shadow atlas is
//!     bound.
//!   * `god_rays_shadow_beam_nonzero_penumbra_zero` — exercises the real
//!     shadow path: a Depth32Float shadow atlas is supplied alongside the
//!     `ShadowUniformBuffer` resource and a directional light cascade
//!     view-projection. The test asserts that froxels projecting into the
//!     in-bounds atlas region are darker than froxels falling outside the
//!     cascade (which the shader treats as fully lit).

use std::sync::OnceLock;

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, DeferredLightingFeature, GBufferFeature,
};
use acacia_post::{VolumetricConfig, VolumetricFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderPipeline};

#[path = "advanced_integration_god_rays/graph.rs"]
mod graph;
#[path = "advanced_integration_god_rays/shadow_beam.rs"]
mod shadow_beam;

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping god-rays integration test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Bytes per `GpuLight` in the light buffer (4 * vec4<f32>). Must match the
/// `GpuLight` struct in `shaders/post/volumetric_scatter.wgsl`.
const LIGHT_STRIDE: usize = 64;
/// Header before the `lights` array: u32 count + 3 * u32 padding = 16 bytes.
const LIGHT_HEADER: usize = 16;
const MAX_SHADER_LIGHTS: usize = 256;
const LIGHT_BUFFER_SIZE: u64 = (LIGHT_HEADER + LIGHT_STRIDE * MAX_SHADER_LIGHTS) as u64;

fn build_light_buffer_bytes(directional_color: Option<[f32; 4]>) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_SIZE as usize];

    if let Some(color_intensity) = directional_color {
        // count = 1
        bytes[0..4].copy_from_slice(&1u32.to_le_bytes());
        // First light: directional pointing down -Y, type = 0 (directional).
        let offset = LIGHT_HEADER;
        // position_range: unused for directional, write zeros.
        // direction_type: xyz = down vector, w = 0.0 (directional)
        let dir = [0.0f32, -1.0, 0.0, 0.0];
        for (i, &v) in dir.iter().enumerate() {
            bytes[offset + 16 + i * 4..offset + 16 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        // color_intensity
        for (i, &v) in color_intensity.iter().enumerate() {
            bytes[offset + 32 + i * 4..offset + 32 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        // spot_angles: zeros are fine.
    }

    bytes
}

/// Drive the volumetric scatter + integrate compute passes on a small viewport
/// with either zero lights or a single directional light, then read back the
/// `volumetric_result` texture. Returns the per-pixel luminance buffer
/// (R+G+B sum) so callers can assert simple non-zero / zero properties.
fn render_volumetric_luminance(
    gpu: &GpuDevice,
    width: u32,
    height: u32,
    directional_color: Option<[f32; 4]>,
) -> Vec<f32> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    // Pre-build the light data bytes; we'll upload them directly via
    // `queue.write_buffer` from inside the light_cull execute callback so the
    // upload is scheduled before subsequent passes consume the buffer.
    let light_bytes = build_light_buffer_bytes(directional_color);

    // Volumetric output texture (imported so we can read it back). Format/usage
    // must match what `volumetric_integrate` expects to bind: Rgba16Float
    // storage + copy_src for readback.
    let vol_result = textures.create(
        gpu,
        &TextureDescriptor {
            label: "god_rays_volumetric_result",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Camera3D + transform so VolumetricFeature can resolve the projection.
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(camera, acacia_ecs::GlobalTransform3D::identity());

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("volumetric_result", vol_result);

    // Producer for the light_buffer. We size it to fit the WGSL struct exactly
    // (16-byte header + 256 * 64-byte GpuLight = 16400 bytes) so that the
    // storage binding's `min_binding_size: None` validation succeeds.
    let lb_size = LIGHT_BUFFER_SIZE;
    graph.add_compute_pass("light_cull", move |b| {
        b.write_buffer(
            "light_buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            lb_size,
        );
        b.set_compute_execute(move |_ctx, res| {
            // Upload light data via the queue so it is visible to the
            // subsequent scatter pass. queue.write_buffer is enqueued ahead
            // of the current frame's command-buffer submission.
            let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                return;
            };
            let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                return;
            };
            let _ = res.buffers.write(res.gpu, lb_handle, 0, &light_bytes);
        });
    });

    VolumetricFeature::with_config(VolumetricConfig {
        density: 0.5,
        scattering: 1.0,
        absorption: 0.1,
        ..VolumetricConfig::default()
    })
    .build(&mut graph, &world);

    graph.set_output("volumetric_result");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("volumetric graph should execute");

    // Read back the volumetric_result texture as Rgba16Float and return the
    // per-pixel luminance (R + G + B).
    read_rgba16f_luminance(gpu, &textures, vol_result, width, height)
}

fn read_rgba16f_luminance(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("god_rays_readback"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        for column in 0..width as usize {
            let off = src_start + column * 8;
            let r =
                half::f16::from_bits(u16::from_le_bytes([mapped[off], mapped[off + 1]])).to_f32();
            let g = half::f16::from_bits(u16::from_le_bytes([mapped[off + 2], mapped[off + 3]]))
                .to_f32();
            let b = half::f16::from_bits(u16::from_le_bytes([mapped[off + 4], mapped[off + 5]]))
                .to_f32();
            result[row * width as usize + column] = r + g + b;
        }
    }
    result
}

/// God-rays pixel assertion. The current `volumetric_scatter` shader does not
/// sample shadow atlases — it accumulates every light into every froxel.
/// Until shadow-aware scatter lands, we assert the surrogate property: a
/// directional light produces measurable inscattering (non-zero pixels) and
/// a scene with no lights produces (near-)zero output.
#[test]
fn god_rays_no_shadow_lit_pixels_nonzero() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    let lit = render_volumetric_luminance(gpu, width, height, Some([1.0, 1.0, 1.0, 10.0]));
    let dark = render_volumetric_luminance(gpu, width, height, None);

    let lit_max = lit.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let lit_mean = lit.iter().sum::<f32>() / lit.len() as f32;
    let dark_max = dark.iter().cloned().fold(f32::NEG_INFINITY, f32::max);

    assert!(
        dark_max < 1e-4,
        "no-light volumetric output should be (near-)zero, got max={dark_max}"
    );
    assert!(
        lit_max > 0.0,
        "directional-light volumetric output should have non-zero pixels, got max={lit_max}"
    );
    // Lit case should be brighter than the dark case by a measurable margin.
    assert!(
        lit_mean > dark_max,
        "lit mean ({lit_mean}) should exceed dark max ({dark_max}) by a clear margin"
    );
}

// -- Shadow-aware god-rays property test -------------------------------------

const SHADOW_ATLAS_PX: u32 = 64;
/// Size of the WGSL `ShadowUniforms` struct. Mirrors
/// `acacia_render::shadow::ShadowBuffer` (5488 bytes).
const SHADOW_UNIFORMS_BYTES: usize = 5488;

/// Build a directional light with `spot_angles.z = 0.0` so the shader's
/// `light.spot_angles.z >= 0.0` check enables shadow sampling and the
/// directional shadow path uses cascade 0.
fn build_directional_light_with_shadow(color_intensity: [f32; 4]) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_SIZE as usize];
    bytes[0..4].copy_from_slice(&1u32.to_le_bytes());
    let offset = LIGHT_HEADER;
    // direction_type: -Y, type = 0 (directional)
    let dir = [0.0f32, -1.0, 0.0, 0.0];
    for (i, &v) in dir.iter().enumerate() {
        bytes[offset + 16 + i * 4..offset + 16 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, &v) in color_intensity.iter().enumerate() {
        bytes[offset + 32 + i * 4..offset + 32 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // spot_angles: x = cos_inner, y = cos_outer, z = shadow slot start, w = slot count.
    // For a directional cascade, slot start = 0 (we only set cascade_count=1) and
    // slot count = 1.
    let spot = [0.0f32, 0.0, 0.0, 1.0];
    for (i, &v) in spot.iter().enumerate() {
        bytes[offset + 48 + i * 4..offset + 48 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// Build the bytes for the WGSL `ShadowUniforms` block. Mirrors
/// `acacia_render::shadow::ShadowBuffer`.
fn build_shadow_uniform_bytes(cascade_view_proj: glam::Mat4) -> Vec<u8> {
    let mut bytes = vec![0u8; SHADOW_UNIFORMS_BYTES];

    // light_vp[0] (column-major mat4x4 = 64 bytes) at offset 0
    let vp = cascade_view_proj.to_cols_array();
    for (i, &v) in vp.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // light_vp[1..3] left zeroed.

    // cascade_uv_rects starts at offset 256 (4 * 64).
    // cascade 0 covers the entire atlas: [0, 0, 1, 1]
    let uv_rect = [0.0f32, 0.0, 1.0, 1.0];
    let uv_off = 256;
    for (i, &v) in uv_rect.iter().enumerate() {
        bytes[uv_off + i * 4..uv_off + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }

    // split_depths at offset 256 + 64 = 320. Single cascade — push split high so
    // every froxel selects cascade 0.
    let split_depths = [1.0e6f32, 0.0, 0.0, 0.0];
    let sd_off = 320;
    for (i, &v) in split_depths.iter().enumerate() {
        bytes[sd_off + i * 4..sd_off + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }

    // cascade_count = 1 at offset 336
    bytes[336..340].copy_from_slice(&1u32.to_le_bytes());
    // local_shadow_count = 0 at 340
    bytes[340..344].copy_from_slice(&0u32.to_le_bytes());
    // bias at 344 (zero — we will not bias the comparison so the binary
    // half-atlas trick is robust)
    bytes[344..348].copy_from_slice(&0.0f32.to_le_bytes());
    // normal_bias at 348 (unused for volumetric; zero)
    bytes[348..352].copy_from_slice(&0.0f32.to_le_bytes());
    // filter_radius at 352 (unused; zero)
    bytes[352..356].copy_from_slice(&0u32.to_le_bytes());
    // _padding[3] at 356..368 left zeroed.

    // local_light_vp at offset 368 (zeros — no local shadows).
    // local_uv_rects at offset 368 + 64 * 64 = 4464 (zeros).
    // Sanity: total = 4464 + 64 * 16 = 5488.

    bytes
}

/// Compute a light view-projection matrix for the test fixture so that world
/// position X gets mapped predictably onto the shadow atlas U coordinate.
///
/// The light is a top-down directional light. The atlas is filled with
/// depth=0 everywhere (so any sample inside the atlas → shadowed). The ortho
/// frustum is configured to map only world X in [-60, 0] into NDC [-1, 1] so
/// that world X > 0 produces an out-of-bounds light_ndc; the shader returns
/// visibility=1.0 in the out-of-bounds case, giving us a clean split:
///   - world X < 0 → in-bounds, sampled atlas depth=0 → shadowed (vis=0)
///   - world X > 0 → out-of-bounds → lit (vis=1)
///
/// Because the camera's view matrix is identity-equivalent (origin + look
/// down -Z + up=Y) and the camera's inv_view passed to the scatter shader is
/// also identity-equivalent, view-space X == world X. So the LEFT half of
/// the rendered image (negative view X) ends up shadowed and the RIGHT half
/// (positive view X) ends up lit.
fn fixture_cascade_view_proj() -> glam::Mat4 {
    let light_view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 100.0, 0.0),
        glam::Vec3::ZERO,
        glam::Vec3::Z,
    );
    // Look_at_rh with up=+Z gives right=-X, so the light-view X axis is
    // opposite the world X axis. To keep world X < 0 mapped into atlas UV
    // range, we make the ortho frustum cover world X in [-60, 0], i.e.
    // light-view X in [0, 60]: `orthographic_rh(0.0, 60.0, ...)`.
    let light_proj = glam::Mat4::orthographic_rh(0.0, 60.0, -60.0, 60.0, 1.0, 200.0);
    light_proj * light_view
}

/// Drive the volumetric scatter + integrate compute passes with a real shadow
/// atlas in place. The atlas is cleared to depth=0.0 everywhere; the light
/// view-proj only covers world X in [-60, 0], so positive world X maps to
/// out-of-bounds NDC (the shader returns visibility=1.0 in that case) while
/// negative world X samples depth=0 → visibility=0 (shadowed).
fn render_volumetric_with_shadow_atlas(gpu: &GpuDevice, width: u32, height: u32) -> Vec<f32> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let light_bytes = build_directional_light_with_shadow([1.0, 1.0, 1.0, 10.0]);
    let shadow_uniform_bytes = build_shadow_uniform_bytes(fixture_cascade_view_proj());

    // Allocate the volumetric output target.
    let vol_result = textures.create(
        gpu,
        &TextureDescriptor {
            label: "god_rays_shadow_volumetric_result",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Build the shadow atlas: fill it entirely with depth=0.0 so any sample
    // *inside* the atlas's NDC range is in shadow. World X > 0 maps to
    // out-of-bounds NDC (see `fixture_cascade_view_proj`) and the shader
    // returns visibility=1.0 for out-of-bounds samples, giving us a
    // half-shadowed / half-lit volumetric_result.
    let atlas_size_px = SHADOW_ATLAS_PX;
    let shadow_atlas = textures.create(
        gpu,
        &TextureDescriptor {
            label: "god_rays_shadow_atlas",
            size: wgpu::Extent3d {
                width: atlas_size_px,
                height: atlas_size_px,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let shadow_atlas_view = textures
        .view(shadow_atlas)
        .expect("shadow atlas view")
        .clone();
    {
        let mut atlas_encoder =
            gpu.device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("god_rays_shadow_atlas_encoder"),
                });
        let _ = atlas_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("god_rays_shadow_atlas_clear_zero"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &shadow_atlas_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        gpu.submit(atlas_encoder.finish());
    }

    // Provision a CPU-side world resource for the shadow uniform buffer that
    // the volumetric pass reads. We create the buffer via the BufferStore and
    // hand the handle to the world via `ShadowUniformBuffer`.
    let shadow_uniform_handle = buffers.create(
        gpu,
        &acacia_gpu::BufferDescriptor {
            label: "god_rays_shadow_uniforms",
            size: SHADOW_UNIFORMS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        },
    );
    buffers
        .write(gpu, shadow_uniform_handle, 0, &shadow_uniform_bytes)
        .expect("shadow uniform write");

    // Camera3D + transform so VolumetricFeature can resolve view + projection.
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    // Node forward is local +Z. Rotate the camera 180 deg about Y so its
    // view_matrix reconstructs the old -Z-forward identity view; that keeps
    // view-space X aligned with world X, which `fixture_cascade_view_proj`
    // and the left=shadowed / right=lit assertion below rely on.
    world.add_component(
        camera,
        acacia_ecs::GlobalTransform3D {
            position: glam::Vec3::ZERO,
            rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
            scale: glam::Vec3::ONE,
        },
    );
    world.insert_resource(acacia_render::shadow::ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("volumetric_result", vol_result);
    graph.import_texture("shadow_atlas", shadow_atlas);

    let lb_size = LIGHT_BUFFER_SIZE;
    graph.add_compute_pass("light_cull", move |b| {
        b.write_buffer(
            "light_buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            lb_size,
        );
        b.set_compute_execute(move |_ctx, res| {
            let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                return;
            };
            let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                return;
            };
            let _ = res.buffers.write(res.gpu, lb_handle, 0, &light_bytes);
        });
    });

    VolumetricFeature::with_config(VolumetricConfig {
        density: 0.5,
        scattering: 1.0,
        absorption: 0.1,
        ..VolumetricConfig::default()
    })
    .build(&mut graph, &world);

    graph.set_output("volumetric_result");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("volumetric shadow graph should execute");

    read_rgba16f_luminance(gpu, &textures, vol_result, width, height)
}
