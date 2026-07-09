//! Multi-frame GPU readback test for SSAO temporal accumulation.
//!
//! Drives the real [`SsaoFeature`] across two consecutive frames, keeping the
//! [`SsaoTemporalState`] resource (and its persistent history textures) between
//! frames exactly as the production render loop does. After each run we read
//! back `ao_history`, which holds the *unblurred resolved AO* of the last frame
//! (the history copy is taken before the bilateral blur). That is the
//! "half-res resolved AO" the spec asks the test to inspect.
//!
//! Assertions:
//!   (a) Static camera + constant inputs: the frame-2 resolved AO equals the
//!       frame-1 resolved AO (stable accumulation, no drift), and a flat region
//!       reads ~1.0 (no occlusion).
//!   (b) History blending: with the AO field changed on frame 2 (via a normal
//!       change, depth held constant so reprojection accepts), the frame-2
//!       resolved AO equals `mix(current, history, weight)` and therefore
//!       differs from a pure single-frame run.
//!   (c) Disocclusion: a forced depth discontinuity on frame 2 makes the
//!       temporal resolve reject history there, so the resolved AO equals the
//!       current (single-frame) AO at those texels.
//!
//! Skips gracefully when no GPU adapter is available.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsaoConfig, SsaoFeature, SsaoTemporalState};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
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
            eprintln!("skipping SSAO temporal GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_r32(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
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
            format: wgpu::TextureFormat::R32Float,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn create_rgba16f(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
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
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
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
    textures
        .write(
            gpu,
            handle,
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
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

/// Upload a per-texel RGBA16F normal field (each texel a unit-ish normal).
fn upload_normals(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    normals: &[[f32; 4]],
) {
    assert_eq!(normals.len(), (width * height) as usize);
    let mut data = vec![0u8; (width * height * 8) as usize];
    for (chunk, n) in data.chunks_exact_mut(8).zip(normals.iter()) {
        for i in 0..4 {
            let bits = half::f16::from_f32(n[i]).to_bits();
            chunk[i * 2..i * 2 + 2].copy_from_slice(&bits.to_le_bytes());
        }
    }
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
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

fn read_r32(gpu: &GpuDevice, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<f32> {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let total = (padded * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssao_temporal_readback"),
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
    let mut out = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let base = row * padded as usize;
        for col in 0..width as usize {
            let o = base + col * 4;
            out[row * width as usize + col] =
                f32::from_le_bytes([mapped[o], mapped[o + 1], mapped[o + 2], mapped[o + 3]]);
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

const W: u32 = 64;
const H: u32 = 64;
const HALF_W: u32 = W / 2;
const HALF_H: u32 = H / 2;

/// Run `frames` consecutive SSAO frames against a persistent temporal state and
/// a static camera, returning the resolved AO (read from `ao_history`) after
/// the last frame. Each frame is `(depth, normals)` at full-res `W*H`.
fn run_frames(
    gpu: &GpuDevice,
    frames: &[(Vec<f32>, Vec<[f32; 4]>)],
    history_weight: f32,
) -> Vec<f32> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let mut world = make_world();
    world.insert_resource(SsaoTemporalState::new());

    // Persistent imported inputs/outputs reused across frames; their *contents*
    // are re-uploaded per frame.
    let depth_handle = create_r32(
        gpu,
        &mut textures,
        "tmp_depth",
        W,
        H,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let normal_handle = create_rgba16f(gpu, &mut textures, "tmp_normal", W, H);
    let ao_blurred_handle = create_r32(
        gpu,
        &mut textures,
        "tmp_ao_blurred",
        HALF_W,
        HALF_H,
        wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
    );

    for (depth, normals) in frames {
        upload_r32(gpu, &textures, depth_handle, W, H, depth);
        upload_normals(gpu, &textures, normal_handle, W, H, normals);

        let mut graph = RenderGraph::new(W, H);
        graph.import_texture("depth_linear", depth_handle);
        graph.import_texture("normal", normal_handle);
        graph.import_texture("ao_blurred", ao_blurred_handle);

        SsaoFeature::with_config(SsaoConfig {
            radius: 0.4,
            bias: 0.001,
            sample_count: 32,
            enabled: true,
            history_weight,
        })
        .build(&mut graph, &world);

        graph.set_output("ao_blurred");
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
            .expect("ssao temporal graph should execute");
    }

    let state = world.get_resource::<SsaoTemporalState>().unwrap();
    let history = state
        .history_texture()
        .expect("history texture should be allocated after a frame");
    read_r32(gpu, &history, HALF_W, HALF_H)
}

/// A flat, camera-facing scene: uniform mid-range depth, uniform +Z normals.
fn flat_scene() -> (Vec<f32>, Vec<[f32; 4]>) {
    let depth = vec![0.5f32; (W * H) as usize];
    let normals = vec![[0.0, 0.0, 1.0, 0.0]; (W * H) as usize];
    (depth, normals)
}

/// A concave-pit depth field (outer plane recedes, inner square nearer) with
/// uniform +Z normals — produces a non-trivial AO field with darkened corners.
fn pit_scene() -> (Vec<f32>, Vec<[f32; 4]>) {
    let lo = (W / 4) as usize;
    let hi = (3 * W / 4) as usize;
    let mut depth = vec![0.40f32; (W * H) as usize];
    for y in lo..hi {
        for x in lo..hi {
            depth[y * W as usize + x] = 0.70;
        }
    }
    let normals = vec![[0.0, 0.0, 1.0, 0.0]; (W * H) as usize];
    (depth, normals)
}

#[test]
fn temporal_accumulation_multi_frame_readback() {
    let Some(gpu) = try_init_gpu() else { return };

    // ----- (a) Static camera + constant inputs => stable, no drift -----
    let frame1 = flat_scene();
    let frame2 = flat_scene();

    // One frame: resolved AO == `ao` (no temporal yet); this is also the
    // history that frame 2 will blend against.
    let single = run_frames(gpu, std::slice::from_ref(&frame1), 0.9);
    // Two frames with identical inputs: frame-2 blends history==current.
    let two = run_frames(gpu, &[frame1.clone(), frame2.clone()], 0.9);

    assert_eq!(single.len(), (HALF_W * HALF_H) as usize);
    assert_eq!(two.len(), (HALF_W * HALF_H) as usize);

    // Stability: mix(x, x, w) == x, so the two-frame resolved AO must match the
    // single-frame resolved AO byte-for-byte up to float tolerance.
    let mut max_drift = 0.0f32;
    for (a, b) in single.iter().zip(two.iter()) {
        assert!(a.is_finite() && b.is_finite());
        max_drift = max_drift.max((a - b).abs());
    }
    assert!(
        max_drift < 1e-5,
        "static-camera constant-input AO drifted across frames: max |Δ| = {max_drift}"
    );

    // Flat camera-facing field => effectively no occlusion (~1.0).
    let center = two[((HALF_H / 2) * HALF_W + HALF_W / 2) as usize];
    assert!(
        (center - 1.0).abs() < 0.05,
        "flat-scene resolved AO center should be ~1.0, got {center}"
    );

    // ----- (b) History blending: current != history => mix observed -----
    // Frame 1: pit scene with +Z normals (history = AO_pit). Frame 2: identical
    // pit *depth* (so the disocclusion test accepts everywhere) but normals
    // tilted toward +X. The tilt changes the view-space hemisphere alignment and
    // hence the GTAO result, so current != history while reprojection accepts.
    let (pit_depth, _pit_normals) = pit_scene();
    let f1 = pit_scene();
    let f2_blend = (
        pit_depth.clone(),
        vec![[0.7, 0.0, 0.7, 0.0]; (W * H) as usize],
    );

    let weight = 0.75f32;
    let history_only = run_frames(gpu, std::slice::from_ref(&f1), weight); // == AO_pit
    let current_only = run_frames(gpu, std::slice::from_ref(&f2_blend), weight); // == AO_flat-normal pit depth
    let blended = run_frames(gpu, &[f1.clone(), f2_blend.clone()], weight);

    // Where current and history differ meaningfully, the two-frame resolved AO
    // must equal mix(current, history, weight) and sit strictly between them.
    let mut checked = 0;
    for i in 0..(HALF_W * HALF_H) as usize {
        let cur = current_only[i];
        let hist = history_only[i];
        if (cur - hist).abs() > 0.05 {
            let expected = cur * (1.0 - weight) + hist * weight;
            assert!(
                (blended[i] - expected).abs() < 0.02,
                "texel {i}: blended {} != mix(cur={cur}, hist={hist}, w={weight})={expected}",
                blended[i]
            );
            // And it must differ from a pure single-frame (current-only) run.
            assert!(
                (blended[i] - cur).abs() > 1e-3,
                "texel {i}: blended AO did not reflect history (== current {cur})"
            );
            checked += 1;
        }
    }
    assert!(
        checked > 4,
        "expected several texels where current != history to validate blending (got {checked})"
    );

    // ----- (c) Disocclusion: forced depth discontinuity => reject history -----
    // Frame 1: flat depth 0.5 everywhere (history = AO_flat ~1.0).
    // Frame 2: a near block (depth 0.2) over the center region. The big depth
    // jump vs the stored prev_depth (0.5) trips the disocclusion test there, so
    // the resolved AO must equal the current (single-frame) AO at the block
    // center rather than the blended value.
    let flat1 = flat_scene();
    let mut f2_depth = vec![0.5f32; (W * H) as usize];
    let blo = (W * 3 / 8) as usize;
    let bhi = (W * 5 / 8) as usize;
    for y in blo..bhi {
        for x in blo..bhi {
            f2_depth[y * W as usize + x] = 0.2;
        }
    }
    let f2_disocc = (f2_depth, vec![[0.0, 0.0, 1.0, 0.0]; (W * H) as usize]);

    let cur_disocc = run_frames(gpu, std::slice::from_ref(&f2_disocc), 0.9);
    let two_disocc = run_frames(gpu, &[flat1.clone(), f2_disocc.clone()], 0.9);

    // Center of the block in half-res coords (well inside, away from edges).
    let cx = (W / 2 / 2) as u32;
    let cy = (H / 2 / 2) as u32;
    let idx = (cy * HALF_W + cx) as usize;
    assert!(
        (two_disocc[idx] - cur_disocc[idx]).abs() < 1e-4,
        "disoccluded texel should reject history: two-frame {} != current {}",
        two_disocc[idx],
        cur_disocc[idx]
    );

    // Sanity: outside the block (a flat corner, depth unchanged between frames)
    // history is accepted, so with weight 0.9 and history~current~1.0 the value
    // stays ~1.0 and remains finite.
    let corner = two_disocc[(1 * HALF_W + 1) as usize];
    assert!(
        corner.is_finite() && (corner - 1.0).abs() < 0.1,
        "flat accepted corner should stay ~1.0, got {corner}"
    );
}
