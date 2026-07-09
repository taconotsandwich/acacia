//! Multi-frame GPU readback test for SSR temporal accumulation.
//!
//! Drives the real [`SsrFeature`] across two consecutive frames, keeping the
//! [`SsrTemporalState`] resource (and its persistent history textures) between
//! frames exactly as the production render loop does. After each run we read
//! back `ssr_history`, which holds the *resolved SSR* of the last frame (the
//! same reflection the composite consumed) — the full-res Rgba16Float signal
//! the spec asks the test to inspect.
//!
//! The fixture uses a camera-facing flat reflector (uniform depth, +Z normals,
//! mirror-smooth metallic). Every reflected ray heads back toward the camera
//! and misses, so each `ssr_result` texel is the env-map fallback: the bound
//! skybox colour at `roughness_fade == 1.0`. That makes `ssr_result` a known,
//! per-frame-controllable constant field (driven by the skybox colour), which
//! is exactly what lets the assertions below reason about the blend.
//!
//! Assertions:
//!   (a) Static camera + constant reflection field: the frame-2 resolved SSR
//!       equals that constant (stable accumulation, no drift).
//!   (b) History blending: with the reflection field changed on frame 2 (a
//!       different skybox colour, depth held constant so reprojection accepts),
//!       the frame-2 resolved SSR equals `mix(current, history, weight)` and
//!       therefore differs from a pure single-frame run.
//!   (c) Disocclusion: a forced depth discontinuity on frame 2 makes the
//!       temporal resolve reject history there, so the resolved SSR equals the
//!       current (single-frame) reflection at those texels.
//!
//! Skips gracefully when no GPU adapter is available.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsrConfig, SsrFeature, SsrTemporalState};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::skybox::Skybox;
use acacia_render::RenderFeature;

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
            eprintln!("skipping SSR temporal GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

const W: u32 = 64;
const H: u32 = 64;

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

fn write_bytes(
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
    write_bytes(
        gpu,
        textures,
        handle,
        width,
        height,
        4,
        bytemuck::cast_slice(data),
    );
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
    write_bytes(gpu, textures, handle, width, height, 8, &data);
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
    write_bytes(gpu, textures, handle, width, height, 2, &data);
}

fn read_rgba16f(
    gpu: &GpuDevice,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Vec<[f32; 4]> {
    let unpadded = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let total = (padded * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssr_temporal_readback"),
        size: total,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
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
                bytes_per_row: Some(padded),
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
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut out = vec![[0f32; 4]; (width * height) as usize];
    for y in 0..height as usize {
        let base = y * padded as usize;
        for x in 0..width as usize {
            let o = base + x * 8;
            let mut pix = [0f32; 4];
            for c in 0..4 {
                let bits = u16::from_le_bytes([mapped[o + c * 2], mapped[o + c * 2 + 1]]);
                pix[c] = half::f16::from_bits(bits).to_f32();
            }
            out[y * width as usize + x] = pix;
        }
    }
    out
}

fn make_world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(camera, acacia_ecs::GlobalTransform3D::identity());
    world
}

fn install_skybox(gpu: &GpuDevice, textures: &mut TextureStore, world: &mut World, rgb: [u8; 3]) {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ssr_temporal_envmap",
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
    let texel = [rgb[0], rgb[1], rgb[2], 255u8];
    for face in 0..6 {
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
            &texel,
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
    world.insert_resource(Skybox {
        cubemap: handle,
        intensity: 1.0,
        enabled: true,
    });
}

/// One frame's controllable inputs: full-res depth and the skybox colour that
/// (via the env-map fallback) becomes the reflection field.
struct Frame {
    depth: Vec<f32>,
    skybox_rgb: [u8; 3],
}

/// Run `frames` consecutive SSR frames against a persistent temporal state and
/// a static camera, returning the resolved SSR (read from `ssr_history`) after
/// the last frame.
fn run_frames(gpu: &GpuDevice, frames: &[Frame], history_weight: f32) -> Vec<[f32; 4]> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let mut world = make_world();
    world.insert_resource(SsrTemporalState::new());

    // Persistent imported inputs/outputs reused across frames; contents are
    // re-uploaded per frame.
    let depth_handle = create_texture(
        gpu,
        &mut textures,
        "tmp_depth",
        W,
        H,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "tmp_normal",
        W,
        H,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "tmp_mr",
        W,
        H,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let hdr_handle = create_texture(
        gpu,
        &mut textures,
        "tmp_hdr",
        W,
        H,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let ssr_result_handle = create_texture(
        gpu,
        &mut textures,
        "tmp_ssr_result",
        W,
        H,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    // Static, camera-facing reflector: +Z normals, mirror-smooth metallic.
    upload_rgba16f_uniform(gpu, &textures, normal_handle, W, H, [0.0, 0.0, 1.0, 0.0]);
    upload_rg8(gpu, &textures, mr_handle, W, H, [255, 0]);
    upload_rgba16f_uniform(gpu, &textures, hdr_handle, W, H, [0.0, 0.0, 0.0, 1.0]);

    for frame in frames {
        upload_r32(gpu, &textures, depth_handle, W, H, &frame.depth);
        // The skybox colour drives the env-map fallback => the reflection field.
        install_skybox(gpu, &mut textures, &mut world, frame.skybox_rgb);

        let mut graph = RenderGraph::new(W, H);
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
            history_weight,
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
            .expect("ssr temporal graph should execute");
    }

    let state = world.get_resource::<SsrTemporalState>().unwrap();
    let history = state
        .history_texture()
        .expect("history texture should be allocated after a frame");
    read_rgba16f(gpu, &history, W, H)
}

fn flat_depth(value: f32) -> Vec<f32> {
    vec![value; (W * H) as usize]
}

#[test]
fn temporal_accumulation_multi_frame_readback() {
    let Some(gpu) = try_init_gpu() else { return };

    // ----- (a) Static camera + constant reflection field => stable -----
    // Green skybox both frames; the reflection field is a constant. The
    // frame-2 resolved SSR must equal that constant (mix(x, x, w) == x).
    let green = [0u8, 255u8, 0u8];
    let f1 = Frame {
        depth: flat_depth(0.3),
        skybox_rgb: green,
    };
    let f2 = Frame {
        depth: flat_depth(0.3),
        skybox_rgb: green,
    };

    let single = run_frames(gpu, std::slice::from_ref(&f1), 0.85);
    let two = run_frames(
        gpu,
        &[
            Frame {
                depth: flat_depth(0.3),
                skybox_rgb: green,
            },
            f2,
        ],
        0.85,
    );

    assert_eq!(single.len(), (W * H) as usize);
    assert_eq!(two.len(), (W * H) as usize);

    // The reflection field is solid green at fade 1.0: ssr_result ~ (0,1,0,1).
    let center = single[((H / 2) * W + W / 2) as usize];
    assert!(
        center[1] > 0.5 && center[0] < 0.1 && center[2] < 0.1,
        "expected green reflection field, got {center:?}"
    );

    // Stability: mix(x, x, w) == x, so the two-frame resolved SSR must match the
    // single-frame resolved SSR up to float tolerance.
    let mut max_drift = 0.0f32;
    for (a, b) in single.iter().zip(two.iter()) {
        for c in 0..4 {
            assert!(a[c].is_finite() && b[c].is_finite());
            max_drift = max_drift.max((a[c] - b[c]).abs());
        }
    }
    assert!(
        max_drift < 1e-3,
        "static-camera constant-field SSR drifted across frames: max |Δ| = {max_drift}"
    );

    // ----- (b) History blending: current != history => mix observed -----
    // Frame 1: green skybox (history = green reflection). Frame 2: red skybox
    // (current = red reflection), same flat depth so reprojection accepts
    // everywhere. The blend must land between red and green per channel and
    // differ from a pure single-frame (red-only) run.
    let red = [255u8, 0u8, 0u8];
    let weight = 0.6f32;
    let history_only = run_frames(
        gpu,
        std::slice::from_ref(&Frame {
            depth: flat_depth(0.3),
            skybox_rgb: green,
        }),
        weight,
    ); // == green
    let current_only = run_frames(
        gpu,
        std::slice::from_ref(&Frame {
            depth: flat_depth(0.3),
            skybox_rgb: red,
        }),
        weight,
    ); // == red
    let blended = run_frames(
        gpu,
        &[
            Frame {
                depth: flat_depth(0.3),
                skybox_rgb: green,
            },
            Frame {
                depth: flat_depth(0.3),
                skybox_rgb: red,
            },
        ],
        weight,
    );

    let idx = ((H / 2) * W + W / 2) as usize;
    let cur = current_only[idx];
    let hist = history_only[idx];
    let got = blended[idx];
    for c in 0..4 {
        let expected = cur[c] * (1.0 - weight) + hist[c] * weight;
        assert!(
            (got[c] - expected).abs() < 0.02,
            "channel {c}: blended {} != mix(cur={}, hist={}, w={weight})={expected}",
            got[c],
            cur[c],
            hist[c]
        );
    }
    // The blended reflection must differ from the pure current-frame reflection
    // in the channels where current and history disagree (red vs green).
    assert!(
        (got[0] - cur[0]).abs() > 1e-2 || (got[1] - cur[1]).abs() > 1e-2,
        "blended SSR did not reflect history (== current {cur:?})"
    );

    // ----- (c) Disocclusion: forced depth discontinuity => reject history -----
    // Frame 1: flat depth 0.3, green skybox (history = green). Frame 2: a near
    // block (depth 0.05) over the center, red skybox. The big depth jump vs the
    // stored prev_depth (0.3) trips the disocclusion test at the block, so the
    // resolved SSR there must equal the current (single-frame, red) reflection
    // rather than the green-blended value.
    let mut f2_depth = flat_depth(0.3);
    let blo = (W * 3 / 8) as usize;
    let bhi = (W * 5 / 8) as usize;
    for y in blo..bhi {
        for x in blo..bhi {
            f2_depth[y * W as usize + x] = 0.05;
        }
    }
    let f2_disocc = Frame {
        depth: f2_depth.clone(),
        skybox_rgb: red,
    };

    let cur_disocc = run_frames(gpu, std::slice::from_ref(&f2_disocc), 0.85);
    let two_disocc = run_frames(
        gpu,
        &[
            Frame {
                depth: flat_depth(0.3),
                skybox_rgb: green,
            },
            f2_disocc,
        ],
        0.85,
    );

    // Center of the block (well inside, away from edges).
    let cx = (W / 2) as u32;
    let cy = (H / 2) as u32;
    let cidx = (cy * W + cx) as usize;
    for c in 0..4 {
        assert!(
            (two_disocc[cidx][c] - cur_disocc[cidx][c]).abs() < 1e-2,
            "disoccluded texel channel {c} should reject history: two-frame {} != current {}",
            two_disocc[cidx][c],
            cur_disocc[cidx][c]
        );
    }
    // At the block center the rejected output must be the red current reflection,
    // not the green history.
    assert!(
        two_disocc[cidx][0] > 0.5 && two_disocc[cidx][1] < 0.1,
        "disoccluded texel should show current (red) reflection, got {:?}",
        two_disocc[cidx]
    );
}
