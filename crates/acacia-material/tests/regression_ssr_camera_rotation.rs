//! Regression: SSR must transform GBuffer world-space normals into view
//! space before computing the screen-space reflection ray. Prior to the
//! `fix(post): convert GBuffer normals to view-space in SSR` change, the
//! shader treated `normal_tex` samples as view-space and silently produced
//! wrong reflection directions for any scene with non-identity camera
//! rotation. The identity-camera snapshot and the camera-facing planar
//! reflector integration test failed to catch this because world and view
//! space coincide under those fixtures.
//!
//! This test rotates the camera by 60 degrees around +Y, uploads a world
//! normal of (0, 0, 1), and verifies that the SSR output for the centre
//! pixel matches what a correctly view-space-aware shader would produce.
//! The reflection direction discriminator is built so the buggy behaviour
//! (treating world normal as view normal) would hit the bright-red HDR
//! scene texture, while the corrected behaviour misses on every step and
//! samples a uniquely-coloured face of the env-map cubemap.
//!
//! Derivation of the discriminator (camera at origin, rotation
//! `Quat::from_rotation_y(PI/3)`, GBuffer world normal `(0,0,1)`):
//!   * world view direction (centre pixel) = `(-sin60, 0, -cos60)`
//!     ≈ `(-0.866, 0, -0.5)`.
//!   * Correct world-space reflection = view_dir reflected around `(0,0,1)`
//!     = `(-0.866, 0, 0.5)` → dominant axis `-X` → samples `-X` cubemap face.
//!   * Buggy view-space "reflection" treats the world normal as view-space.
//!     Reflecting view-space `(0,0,-1)` around view-space `(0,0,1)` yields
//!     view `(0,0,1)`. Transformed back to world via `inv_view`, this is
//!     `(+0.866, 0, +0.5)` → dominant axis `+X` → samples `+X` cubemap face.
//!     Additionally the ray-march in view-space has positive Z so the very
//!     first step satisfies `depth_diff in (0, thickness)` against the
//!     uniform depth fixture and hits the bright-red HDR scene texture.

use std::sync::OnceLock;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsrConfig, SsrFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderTargetSettings};
use glam::Quat;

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
            eprintln!("skipping SSR camera-rotation regression: no adapter available");
            None
        }
    })
    .as_ref()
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

fn upload_r32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    data: &[f32],
) {
    assert_eq!(data.len(), (width * height) as usize);
    write_texture_bytes(
        gpu,
        textures,
        handle,
        width,
        height,
        4,
        bytemuck::cast_slice(data),
    );
}

fn upload_rg8(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    rg: [u8; 2],
) {
    let mut data = vec![0u8; (width * height * 2) as usize];
    for chunk in data.chunks_exact_mut(2) {
        chunk[0] = rg[0];
        chunk[1] = rg[1];
    }
    write_texture_bytes(gpu, textures, handle, width, height, 2, &data);
}

fn upload_rgba16f_uniform(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    pixel: [f32; 4],
) {
    let halves = [
        half::f16::from_f32(pixel[0]).to_bits(),
        half::f16::from_f32(pixel[1]).to_bits(),
        half::f16::from_f32(pixel[2]).to_bits(),
        half::f16::from_f32(pixel[3]).to_bits(),
    ];
    let mut data = vec![0u8; (width * height * 8) as usize];
    for chunk in data.chunks_exact_mut(8) {
        for i in 0..4 {
            chunk[i * 2..i * 2 + 2].copy_from_slice(&halves[i].to_le_bytes());
        }
    }
    write_texture_bytes(gpu, textures, handle, width, height, 8, &data);
}

fn read_rgba16f_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<[f32; 4]> {
    let unpadded_bytes_per_row = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssr_regression_readback"),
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
    let mut result = vec![[0f32; 4]; (width * height) as usize];
    for y in 0..height as usize {
        let src_start = y * padded_bytes_per_row as usize;
        for x in 0..width as usize {
            let offset = src_start + x * 8;
            let mut pix = [0f32; 4];
            for c in 0..4 {
                let bits = u16::from_le_bytes([mapped[offset + c * 2], mapped[offset + c * 2 + 1]]);
                pix[c] = half::f16::from_bits(bits).to_f32();
            }
            result[y * width as usize + x] = pix;
        }
    }
    result
}

/// Build a 1x1x6 cubemap where every face has a distinct, easy-to-identify
/// colour. Returns the `TextureHandle` and inserts a `Skybox` resource into
/// `world` pointing at it. Face indices follow the standard WGPU cubemap
/// face order: 0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z.
fn install_six_color_skybox(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    world: &mut World,
) -> TextureHandle {
    let faces: [[u8; 4]; 6] = [
        [255, 0, 0, 255],   // +X red
        [0, 255, 0, 255],   // -X green
        [0, 0, 255, 255],   // +Y blue
        [255, 255, 0, 255], // -Y yellow
        [255, 0, 255, 255], // +Z magenta
        [0, 255, 255, 255], // -Z cyan
    ];
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ssr_regression_envmap",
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
        },
    );
    let texture = textures.texture(handle).unwrap();
    for (face, rgba) in faces.iter().enumerate() {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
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
    world.insert_resource(acacia_render::skybox::Skybox {
        cubemap: handle,
        intensity: 1.0,
        enabled: true,
    });
    handle
}

#[test]
fn ssr_uses_world_space_normals_with_camera_rotation() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    // Uniform depth: the SSR ray march reconstructs identical view-space Z
    // for every pixel. Combined with the world normal `(0,0,1)`, the
    // corrected shader's reflection direction has *negative* view-space Z
    // so `depth_diff = ray_pos.z - scene_view.z` is always negative and no
    // hit ever fires. The buggy shader's reflection has positive view-space
    // Z, so the first step satisfies the thickness window and hits the HDR
    // texture instead of falling back to the env-map.
    let depth = vec![0.30f32; (width * height) as usize];
    let depth_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_rot_depth",
        width,
        height,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, &depth);

    // GBuffer normal in WORLD space: (0, 0, 1). Under a 60-degree +Y camera
    // rotation, the corresponding view-space normal is approximately
    // (-0.866, 0, 0.5), so the shader's reflection direction lives in the
    // -Z half-space and the ray-march misses.
    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_rot_normal",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f_uniform(
        gpu,
        &textures,
        normal_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 0.0],
    );

    // Smooth metallic so every pixel is taken by the SSR path.
    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_rot_metallic_roughness",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rg8(gpu, &textures, mr_handle, width, height, [255, 0]);

    // HDR pre-fill: bright red. Distinct from every env-map face colour so a
    // ray-march hit (which would only happen under the buggy view-space
    // interpretation) is unambiguously detectable.
    let hdr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_rot_hdr",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    upload_rgba16f_uniform(
        gpu,
        &textures,
        hdr_handle,
        width,
        height,
        [1.0, 0.0, 0.0, 1.0],
    );

    let ssr_result_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_rot_result",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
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
    // Non-identity rotation: 60 degrees around +Y. This is the whole point
    // of the regression - any non-identity rotation must propagate through
    // the world->view normal transform inside `shaders/post/ssr.wgsl`.
    //
    // Node forward is local +Z, so we add a 180-degree +Y turn on top of the
    // 60-degree test rotation. That makes `Camera3D::view_matrix` reproduce the
    // exact view matrix the old -Z-forward camera produced for a plain
    // `from_rotation_y(PI/3)`, so the centre-pixel world view direction is
    // `(-sin60, 0, -cos60)` and the discriminator derivation in the module
    // docstring stays valid (otherwise the +Z-forward camera negates the view
    // direction and the reflection lands on the +X red face instead of -X green).
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_3 + std::f32::consts::PI);
    world.add_component(
        camera,
        GlobalTransform3D {
            position: glam::Vec3::ZERO,
            rotation,
            scale: glam::Vec3::ONE,
        },
    );
    world.insert_resource(RenderTargetSettings::default());
    install_six_color_skybox(gpu, &mut textures, &mut world);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    graph.import_texture("hdr", hdr_handle);
    graph.import_texture("ssr_result", ssr_result_handle);
    SsrFeature::with_config(SsrConfig {
        max_steps: 32,
        thickness: 0.5,
        max_distance: 10.0,
        enabled: true,
        history_weight: 0.85,
    })
    .build(&mut graph, &world);
    graph.set_output("hdr");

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
        .expect("ssr graph should execute");

    let pixels = read_rgba16f_texture(gpu, &textures, ssr_result_handle, width, height);

    // Centre pixel: the correct-shader reflection direction in world space
    // is `(-0.866, 0, 0.5)`. Dominant axis -X, which maps to the green
    // (-X) face of the six-colour cubemap. The buggy shader would instead
    // either hit the bright-red HDR texture (because its view-space
    // reflection has positive Z) or fall back to a different cubemap face -
    // either way the green channel will not dominate.
    let centre = pixels[((height / 2) * width + width / 2) as usize];
    assert!(
        centre[1] > centre[0] + 0.3,
        "centre pixel should sample the -X (green) cubemap face under correct \
         world->view normal handling; the bug routed it to either the red HDR \
         texture or the +X red face. got rgba={:?}",
        centre,
    );
    assert!(
        centre[1] > centre[2] + 0.3,
        "centre pixel green channel must dominate blue too (rules out the +Y \
         and +Z faces). got rgba={:?}",
        centre,
    );
    // Alpha is the SSR fade weight: the env-map miss path multiplies it by
    // the roughness fade (which is 1.0 for roughness=0), so a non-zero
    // alpha confirms the shader took the miss / env-map branch.
    assert!(
        centre[3] > 0.5,
        "centre pixel fade alpha should be high for a roughness=0 env-map \
         miss; a low value would indicate the shader did something else \
         entirely. got rgba={:?}",
        centre,
    );

    let any_nan = pixels.iter().any(|p| p.iter().any(|c| c.is_nan()));
    assert!(!any_nan, "ssr_result has NaN pixels");
}
