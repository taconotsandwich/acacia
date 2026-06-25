//! Full-stack smoke render test.
//!
//! Exercises the entire `AdvancedRenderingPlugin` set (SSAO, SSR, volumetric,
//! HiZ, decals) together with the deferred PBR path and IBL resources by
//! driving a real GPU render of a small scene and snapshotting the composite
//! swap-chain output via MSSIM comparison against a checked-in PNG baseline.
//!
//! Approach
//! --------
//! The full PBR-with-everything pipeline needs camera uniforms, light buffer,
//! shadow atlas, IBL prefilter cube + BRDF LUT, GBuffer (albedo / normal /
//! metallic_roughness / emissive / depth) and a skybox cubemap. Instead of
//! driving the entire ECS through `App::update()` (which would require setting
//! up mesh assets, draw collection, instance buffers, ...), the test imports
//! pre-filled GBuffer textures into the graph, the way each of the existing
//! per-feature integration tests does (`advanced_integration_decal`,
//! `snapshot_ssao`, `snapshot_ssr`, ...).
//!
//! The pre-filled GBuffer mimics what a fully rendered PBR scene would have
//! produced:
//!   * a flat ground plane (low metallic / mid-roughness) filling most of the
//!     viewport, with one corner showing a decal-painted region,
//!   * a metallic / low-roughness sphere-equivalent patch in the centre
//!     (exercises IBL specular and SSR),
//!   * normals reconstructed so deferred_lighting / SSAO / SSR all see
//!     plausible inputs,
//!   * emissive.a packs an NDC depth so depth_copy + HiZ + SSAO + SSR all see
//!     a coherent linear depth.
//!
//! This is the closest a single integration test can get to "the whole game
//! scene rendered with everything on" without rebuilding the full ECS draw
//! pipeline. Every advanced rendering pass appears in the compiled DAG; every
//! pass executes on the GPU; the final composite output is what the test
//! snapshots.
//!
//! Marked `#[ignore]` by default. Cross-adapter floating-point jitter through
//! the SSAO GTAO kernel, SSR ray-march, volumetric Henyey-Greenstein, and IBL
//! GGX importance sampler stacks up to noticeably different bytes between
//! GPU vendors, so the SSIM baseline is platform-specific. Run locally with
//! `cargo test -p acacia-material --test full_stack_smoke -- --ignored`.

use std::path::PathBuf;
use std::sync::OnceLock;

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_light::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv};
use acacia_material::{
    create_model_bind_group_layout, AdvancedRenderingConfig, AdvancedRenderingPlugin,
    CameraUniformBuffer, CameraUniforms, CompositeFeature, DeferredLightingFeature,
    DeferredLightingPipelineRes, FullscreenPipelineRes, GBufferFeature, GpuLight, LightBuffer,
    PbrPipelineRes, SkyboxPipelineRes, TonemapFeature,
};
use acacia_post::{HiZConfig, SsaoConfig, SsrConfig, VolumetricConfig};
use acacia_render::camera::{Camera3D, CurrentRenderCameraOutput, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::shadow::ShadowUniformBuffer;
use acacia_render::skybox::Skybox;
use acacia_render::{RenderFeature, RenderPipeline, RenderTargetSettings};
use glam::{Mat4, Quat, Vec3};
use image::{Rgb, RgbImage};
use image_compare::Algorithm;

/// MSSIM threshold for the composite output. The advanced rendering union
/// stacks SSAO + SSR + volumetric + decals + tonemap together, each adding
/// some cross-driver floating-point jitter, so the smoke test asks for a
/// 0.95 score (more lenient than the SSAO-only 0.98 threshold in
/// `snapshot_ssao.rs`).
const SSIM_THRESHOLD: f64 = 0.95;

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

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
            eprintln!("skipping full_stack_smoke test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Compile-time sanity check: `AdvancedRenderingPlugin::with_config(everything)`
/// composes on top of the bare `RenderPipeline` without validation errors and
/// adds every expected feature. Runs without a GPU adapter.
#[test]
fn advanced_plugin_full_config_pipeline_validates() {
    let mut app = App::new();
    // Bring the base PBR features in (gbuffer + deferred_lighting + tonemap +
    // composite). UnlitPlugin is the standard plugin that registers these but
    // pulls in a long list of resources; reproducing just the features keeps
    // the compile-only test focused.
    app.add_resource(RenderPipeline::new());
    {
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.add_feature(Box::new(GBufferFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
    }

    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            volumetric: Some(VolumetricConfig::default()),
            hiz: Some(HiZConfig::default()),
            decals: true,
        },
    ));

    let pipeline = app.world.resource::<RenderPipeline>();
    // 4 base + depth_copy + hiz + ssao + decals + volumetric + ssr = 10.
    assert_eq!(pipeline.feature_count(), 10);
    pipeline
        .validate()
        .expect("full advanced + base PBR pipeline must validate");
}

/// Bytes per `GpuLight` in the light buffer (4 * vec4<f32>). Must match the
/// `GpuLight` struct in `shaders/post/volumetric_scatter.wgsl` and the
/// deferred lighting shader.
const LIGHT_STRIDE: usize = 64;
const LIGHT_HEADER: usize = 16;
const MAX_SHADER_LIGHTS: usize = 256;
const LIGHT_BUFFER_BYTES: usize = LIGHT_HEADER + LIGHT_STRIDE * MAX_SHADER_LIGHTS;

const SHADOW_UNIFORMS_BYTES: usize = 5488;
const SHADOW_ATLAS_PX: u32 = 64;

/// Pack a single directional light into the LightBuffer-on-CPU layout used by
/// `volumetric_scatter.wgsl`. The deferred lighting shader uses the same
/// representation through `LightBuffer::upload`.
fn build_directional_light_bytes(direction: [f32; 3], color_intensity: [f32; 4]) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_BYTES];
    bytes[0..4].copy_from_slice(&1u32.to_le_bytes());
    let off = LIGHT_HEADER;
    // direction_type: xyz = light dir, w = 0.0 (directional)
    let dir = [direction[0], direction[1], direction[2], 0.0];
    for (i, &v) in dir.iter().enumerate() {
        bytes[off + 16 + i * 4..off + 16 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, &v) in color_intensity.iter().enumerate() {
        bytes[off + 32 + i * 4..off + 32 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // spot_angles.w = 1 so volumetric_scatter takes the shadow path; the rest
    // of the slot is zero so deferred_lighting treats it as a directional with
    // no shadow cascade (cascade selection guard is `>= 0`).
    let spot = [0.0f32, 0.0, 0.0, 1.0];
    for (i, &v) in spot.iter().enumerate() {
        bytes[off + 48 + i * 4..off + 48 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// Build a flat `ShadowUniforms` block placing cascade 0 over the entire
/// atlas with depth comparison disabled (depth=0 atlas → fully shadowed,
/// out-of-bounds → fully lit).
fn build_shadow_uniform_bytes(cascade_view_proj: glam::Mat4) -> Vec<u8> {
    let mut bytes = vec![0u8; SHADOW_UNIFORMS_BYTES];
    let vp = cascade_view_proj.to_cols_array();
    for (i, &v) in vp.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // cascade_uv_rects[0] = full atlas at offset 256.
    let uv_rect = [0.0f32, 0.0, 1.0, 1.0];
    for (i, &v) in uv_rect.iter().enumerate() {
        bytes[256 + i * 4..256 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // split_depths at 320: push split high so cascade 0 always wins.
    let split_depths = [1.0e6f32, 0.0, 0.0, 0.0];
    for (i, &v) in split_depths.iter().enumerate() {
        bytes[320 + i * 4..320 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    // cascade_count = 1
    bytes[336..340].copy_from_slice(&1u32.to_le_bytes());
    bytes
}

fn create_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn write_texture_bytes(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    data: &[u8],
) {
    textures
        .write(
            gpu,
            handle,
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bytes_per_pixel),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
}

fn half_le_bytes(v: f32) -> [u8; 2] {
    half::f16::from_f32(v).to_bits().to_le_bytes()
}

/// Build the GBuffer fixture. Each texture mirrors what a real PBR scene
/// would have written:
///
///   * `albedo` — sphere-coloured central patch over a grey plane, with a
///     painted "decal stripe" in one quadrant.
///   * `normal` — view-space +Z (camera-facing) everywhere; the sphere patch
///     gets a softer normal so SSAO sees curvature.
///   * `metallic_roughness` — sphere patch is metallic + smooth (drives SSR /
///     IBL specular); ground plane is dielectric + rougher.
///   * `emissive` — small bright spot in the centre; emissive.a packs an NDC
///     depth value the depth_copy compute pass extracts to depth_linear.
struct GBufferTextures {
    albedo: TextureHandle,
    normal: TextureHandle,
    metallic_roughness: TextureHandle,
    emissive: TextureHandle,
}

fn upload_gbuffer(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    surface_ndc_z: f32,
) -> GBufferTextures {
    let albedo_handle = create_texture(
        gpu,
        textures,
        "smoke_albedo",
        width,
        height,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    let normal_handle = create_texture(
        gpu,
        textures,
        "smoke_normal",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    let mr_handle = create_texture(
        gpu,
        textures,
        "smoke_mr",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );
    let emissive_handle = create_texture(
        gpu,
        textures,
        "smoke_emissive",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
    );

    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    let sphere_radius = width.min(height) as f32 * 0.25;

    let mut albedo = vec![0u8; (width * height * 4) as usize];
    let mut normal = vec![0u8; (width * height * 8) as usize];
    let mut mr = vec![0u8; (width * height * 2) as usize];
    let mut emissive = vec![0u8; (width * height * 8) as usize];

    for y in 0..height {
        for x in 0..width {
            let pidx = (y * width + x) as usize;
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let in_sphere = dist <= sphere_radius;
            let in_decal = x < (width / 4) && y > (height * 3 / 4);

            // Albedo: grey plane, copper-coloured sphere, red-stripe decal.
            let albedo_rgba = if in_sphere {
                [200u8, 130, 90, 255]
            } else if in_decal {
                [220u8, 40, 40, 255]
            } else {
                [120u8, 120, 130, 255]
            };
            let aoff = pidx * 4;
            albedo[aoff..aoff + 4].copy_from_slice(&albedo_rgba);

            // Normal: store world/view space +Z, slightly perturbed inside
            // the sphere so SSAO sees curvature.
            let normal_dir = if in_sphere {
                let t = (1.0 - (dist / sphere_radius).clamp(0.0, 1.0)).powf(1.5);
                let nx = (dx / sphere_radius).clamp(-1.0, 1.0) * 0.4 * t;
                let ny = (dy / sphere_radius).clamp(-1.0, 1.0) * 0.4 * t;
                let nz = (1.0 - nx * nx - ny * ny).max(0.05).sqrt();
                [nx, ny, nz, 0.0]
            } else {
                [0.0, 0.0, 1.0, 0.0]
            };
            let noff = pidx * 8;
            normal[noff..noff + 2].copy_from_slice(&half_le_bytes(normal_dir[0]));
            normal[noff + 2..noff + 4].copy_from_slice(&half_le_bytes(normal_dir[1]));
            normal[noff + 4..noff + 6].copy_from_slice(&half_le_bytes(normal_dir[2]));
            normal[noff + 6..noff + 8].copy_from_slice(&half_le_bytes(normal_dir[3]));

            // Metallic / roughness: sphere is mirror-metallic; plane is
            // dielectric with mid roughness.
            let mr_pair = if in_sphere { [240u8, 30] } else { [0u8, 180] };
            let mroff = pidx * 2;
            mr[mroff..mroff + 2].copy_from_slice(&mr_pair);

            // Emissive: small bright dot near image centre + NDC depth in
            // alpha. The .a packing is the contract depth_copy.wgsl reads.
            let glow = if dist < sphere_radius * 0.25 {
                let t = 1.0 - (dist / (sphere_radius * 0.25));
                [1.5 * t, 0.9 * t, 0.4 * t]
            } else {
                [0.0, 0.0, 0.0]
            };
            let eoff = pidx * 8;
            emissive[eoff..eoff + 2].copy_from_slice(&half_le_bytes(glow[0]));
            emissive[eoff + 2..eoff + 4].copy_from_slice(&half_le_bytes(glow[1]));
            emissive[eoff + 4..eoff + 6].copy_from_slice(&half_le_bytes(glow[2]));
            emissive[eoff + 6..eoff + 8].copy_from_slice(&half_le_bytes(surface_ndc_z));
        }
    }

    write_texture_bytes(gpu, textures, albedo_handle, width, height, 4, &albedo);
    write_texture_bytes(gpu, textures, normal_handle, width, height, 8, &normal);
    write_texture_bytes(gpu, textures, mr_handle, width, height, 2, &mr);
    write_texture_bytes(gpu, textures, emissive_handle, width, height, 8, &emissive);

    GBufferTextures {
        albedo: albedo_handle,
        normal: normal_handle,
        metallic_roughness: mr_handle,
        emissive: emissive_handle,
    }
}

/// Allocate a small skybox cubemap with a simple sky-gradient encoded into
/// each face. Returns the texture handle (kept alive in the `TextureStore`)
/// and the cube view, which is consumed by `IblPrefilteredEnv::build_from`.
fn build_skybox_cube(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> (TextureHandle, wgpu::TextureView) {
    let face_size = 16u32;
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "smoke_skybox",
            size: wgpu::Extent3d {
                width: face_size,
                height: face_size,
                depth_or_array_layers: 6,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    // Each face gets a simple gradient: top=blue, bottom=brown, sides=teal.
    let face_colours: [[f32; 3]; 6] = [
        [0.30, 0.55, 0.75], // +X
        [0.30, 0.55, 0.75], // -X
        [0.55, 0.75, 1.00], // +Y top
        [0.40, 0.32, 0.22], // -Y ground
        [0.30, 0.55, 0.75], // +Z
        [0.30, 0.55, 0.75], // -Z
    ];
    let texture = textures.texture(handle).unwrap();
    for face in 0..6u32 {
        let mut data = Vec::with_capacity((face_size * face_size * 8) as usize);
        for _ in 0..(face_size * face_size) {
            data.extend_from_slice(&half_le_bytes(face_colours[face as usize][0]));
            data.extend_from_slice(&half_le_bytes(face_colours[face as usize][1]));
            data.extend_from_slice(&half_le_bytes(face_colours[face as usize][2]));
            data.extend_from_slice(&half_le_bytes(1.0));
        }
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(face_size * 8),
                rows_per_image: Some(face_size),
            },
            wgpu::Extent3d {
                width: face_size,
                height: face_size,
                depth_or_array_layers: 1,
            },
        );
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("smoke_skybox_cube_view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });
    (handle, view)
}

/// Read back a Rgba8Unorm/Rgba8UnormSrgb texture into an `RgbImage`. The
/// alpha channel is dropped — SSIM is computed on the RGB triple, matching
/// the colour-only "what the player sees" property.
fn read_rgba8_as_rgb(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> RgbImage {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("smoke_readback"),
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
    let mut img = RgbImage::new(width, height);
    for y in 0..height {
        let src_start = y as usize * padded_bytes_per_row as usize;
        for x in 0..width {
            let offset = src_start + x as usize * 4;
            img.put_pixel(
                x,
                y,
                Rgb([mapped[offset], mapped[offset + 1], mapped[offset + 2]]),
            );
        }
    }
    img
}

/// End-to-end full-stack render. Marked `#[ignore]` because the SSIM baseline
/// is GPU-vendor-specific — local-only by default. Run with
/// `cargo test -p acacia-material --test full_stack_smoke -- --ignored`.
#[ignore = "GPU-specific composite output; SSIM baseline only valid for the dev machine"]
#[test]
fn full_stack_pbr_scene_ssim_snapshot() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings {
        sample_count: 1,
        ..RenderTargetSettings::default()
    };

    // --- Camera3D + transform ----------------------------------------------------
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let cam_rot = Quat::IDENTITY;
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
    let view_proj = proj * view;
    let probe_world = view_proj * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let surface_ndc_z = (probe_world.z / probe_world.w).clamp(0.0, 1.0);

    // --- Camera3D uniform buffer + bind group ------------------------------------
    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: cam_pos.to_array(),
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    // --- Instance buffer + pipeline resources for the deferred path -----------
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let deferred_lighting_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let fullscreen_pipeline = FullscreenPipelineRes::new(gpu);

    // --- Single directional light --------------------------------------------
    // spot_angles.z = -1.0 disables shadow sampling for deferred_lighting; the
    // volumetric_scatter shader's surrogate fixture handles its own light data.
    let dir = Vec3::new(-0.3, -1.0, -0.2).normalize();
    let lights = [GpuLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [dir.x, dir.y, dir.z, 0.0],
        color_intensity: [1.0, 0.92, 0.85, 4.0],
        spot_angles: [0.0, 0.0, -1.0, 0.0],
    }];
    light_buffer.upload_lights(gpu, &buffers, &lights);

    // --- Shadow atlas (cleared to depth=1.0 → no shadowing) --------------------
    let shadow_atlas = textures.create(
        gpu,
        &TextureDescriptor {
            label: "smoke_shadow_atlas",
            size: wgpu::Extent3d {
                width: SHADOW_ATLAS_PX,
                height: SHADOW_ATLAS_PX,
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
                    label: Some("smoke_shadow_atlas_clear"),
                });
        let _ = atlas_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("smoke_shadow_atlas_clear_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &shadow_atlas_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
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

    let shadow_uniform_bytes = build_shadow_uniform_bytes(view_proj);
    let shadow_uniform_handle = buffers.create(
        gpu,
        &acacia_gpu::BufferDescriptor {
            label: "smoke_shadow_uniforms",
            size: SHADOW_UNIFORMS_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        },
    );
    buffers
        .write(gpu, shadow_uniform_handle, 0, &shadow_uniform_bytes)
        .expect("write shadow uniforms");

    // --- Skybox cube + IBL resources -------------------------------------------
    //
    // The BRDF LUT and prefiltered cube are constructed via real GPU compute
    // dispatches (the same code paths that production startup runs) and then
    // inserted into the world so deferred_lighting picks them up and routes
    // through the shadow+IBL pipeline variant.
    //
    // Note: the IBL-enabled deferred lighting pipeline layout needs 7 bind
    // groups (IBL lives at group 6). This commit bumps `GpuDevice::required_limits`
    // from `max_bind_groups = 6` to `7` so that pipeline layout actually
    // validates on every wgpu backend; without that fix the deferred lighting
    // IBL shader module fails to create with `group index 6 exceeds the
    // max_bind_groups limit of 6`. See the report for details.
    let (skybox_cube_handle, skybox_cube_view) = build_skybox_cube(gpu, &mut textures);
    let ibl_brdf = IblBrdfLut::new(gpu);
    let ibl_prefilter = IblPrefilteredEnv::build_from(gpu, &skybox_cube_view);
    let ibl_irradiance = IblDiffuseIrradiance::build_from(gpu, &skybox_cube_view);

    let skybox_pipeline = SkyboxPipelineRes::new(
        gpu,
        bind_groups.get_layout(camera_ub.layout).unwrap(),
        &skybox_cube_view,
        1.0,
        &target_settings,
    );

    // --- Pre-filled GBuffer ----------------------------------------------------
    let gbuffer = upload_gbuffer(gpu, &mut textures, width, height, surface_ndc_z);

    // --- Final swap-chain output -----------------------------------------------
    let swapchain = textures.create(
        gpu,
        &TextureDescriptor {
            label: "smoke_swapchain",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // --- World population ------------------------------------------------------
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(
        camera_entity,
        acacia_ecs::GlobalTransform3D {
            position: cam_pos,
            rotation: cam_rot,
            scale: Vec3::ONE,
        },
    );
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_lighting_pipeline);
    world.insert_resource(fullscreen_pipeline);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    // Empty draw lists — the GBuffer pass is a no-op since we import pre-filled
    // GBuffer textures. The deferred_lighting pass still runs a fullscreen
    // triangle that reads the imported albedo / normal / metallic_roughness /
    // emissive textures.
    world.insert_resource(acacia_material::DrawLists::new());
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
    world.insert_resource(ibl_brdf);
    world.insert_resource(ibl_prefilter);
    world.insert_resource(ibl_irradiance);
    world.insert_resource(Skybox {
        cubemap: skybox_cube_handle,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(skybox_pipeline);
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_skybox: false,
    });

    // --- Build the full advanced graph -----------------------------------------
    //
    // Mirrors `snapshot_render_graph_topology.rs::build_full_advanced_graph`
    // exactly, except we import pre-filled GBuffer + shadow_atlas textures and
    // run for real on the GPU.
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            volumetric: Some(VolumetricConfig::default()),
            hiz: Some(HiZConfig::default()),
            decals: true,
        },
    ));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("albedo", gbuffer.albedo);
    graph.import_texture("normal", gbuffer.normal);
    graph.import_texture("metallic_roughness", gbuffer.metallic_roughness);
    graph.import_texture("emissive", gbuffer.emissive);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("swapchain", swapchain);
    graph.set_color_load();

    // Producer for light_buffer so volumetric_scatter has something to read.
    // We populate the buffer via the queue once the graph allocates it.
    let light_bytes = build_directional_light_bytes([-0.3, -1.0, -0.2], [1.0, 0.92, 0.85, 4.0]);
    graph.add_compute_pass("light_cull", move |b| {
        b.write_buffer(
            "light_buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            LIGHT_BUFFER_BYTES as u64,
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

    // GBuffer is pre-filled; we still need a pass that "produces" the slots so
    // the graph compiler accepts the data dependencies. A no-op render pass
    // writing to the imported textures keeps the topology identical to the
    // production graph without re-running real GBuffer GPU work.
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
        b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
        b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", target_settings.depth_format);
        b.set_execute_with_world(|_ctx, _world, _res| {
            // No-op: the imported textures already hold the fixture contents.
        });
    });

    let pipeline = app.world.resource::<RenderPipeline>();
    pipeline.build_graph(&mut graph, &world);

    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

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
        .expect("full-stack render graph should execute");

    // --- Readback + SSIM compare ----------------------------------------------
    let actual = read_rgba8_as_rgb(gpu, &textures, swapchain, width, height);

    let baseline_path: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
        .join("full_stack_smoke__pbr_scene.png");

    if !baseline_path.exists() {
        actual
            .save(&baseline_path)
            .expect("write fresh full-stack smoke baseline PNG");
        panic!(
            "wrote new full-stack baseline at {}; review the image and re-run the test to confirm",
            baseline_path.display()
        );
    }

    let baseline = image::open(&baseline_path)
        .unwrap_or_else(|e| panic!("read baseline {}: {e}", baseline_path.display()))
        .into_rgb8();
    assert_eq!(
        baseline.dimensions(),
        actual.dimensions(),
        "baseline {} dimensions {:?} do not match actual {:?}",
        baseline_path.display(),
        baseline.dimensions(),
        actual.dimensions(),
    );

    let similarity =
        image_compare::rgb_similarity_structure(&Algorithm::MSSIMSimple, &baseline, &actual)
            .expect("MSSIM compare on equal-size RgbImages");

    eprintln!(
        "full_stack_smoke MSSIM score = {:.6} (threshold {:.6})",
        similarity.score, SSIM_THRESHOLD
    );

    assert!(
        similarity.score >= SSIM_THRESHOLD,
        "full-stack smoke MSSIM score {:.6} fell below threshold {:.6} (baseline: {})",
        similarity.score,
        SSIM_THRESHOLD,
        baseline_path.display(),
    );
}
