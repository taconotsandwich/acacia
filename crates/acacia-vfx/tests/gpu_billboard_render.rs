//! GPU indirect-billboard render-to-texture integration test (spec §10 "Indirect
//! Rendering").
//!
//! The compute path (spawn -> simulate -> compact, free-list lifecycle) is
//! verified on a real device by `gpu_compute.rs`; the CPU billboard rasterization
//! by `gpu_render.rs`. This test closes the last gap: it proves the GPU-simulated
//! particles actually *render* through the new vertex-pull indirect draw
//! (`VfxGpuBillboardPipeline` + `billboard_gpu.wgsl` + `draw_indexed_indirect`),
//! end to end on real hardware, driving the EXACT production code:
//!
//!   * buffers come from `ParticleGpuBuffers::acquire` (the production allocator,
//!     which seeds the free list),
//!   * a few frames are recorded by `VfxGpuPipelines::record_emitter_frame` (the
//!     same spawn -> sim -> reset -> compact sequence the orchestrator runs), so
//!     `alive_indices` + `indirect_args.instance_count` are produced by the real
//!     compute kernels, and
//!   * the draw uses the production `VfxGpuBillboardPipeline` (its real shader,
//!     vertex layout, view + storage bind-group layouts, blend, depth state) and
//!     `pass.draw_indexed_indirect(&buffers.indirect_args, 0)` — the CPU never
//!     reads the alive count back.
//!
//! Setup: a point emitter at the world origin with speed range `[0, 0]` (so every
//! spawned particle stays exactly at the origin) and a long lifetime (so spawns
//! accumulate). The GPU spawn kernel initializes each particle to
//! `color = (1, 1, 1, 1)` (white), `size = 1.0`, so the indirect draw renders N
//! overlapping size-1.0 WHITE billboards centered at the origin. The test asserts
//! on the framebuffer:
//!
//!   * the center pixel is the particle color (white), not the cleared black
//!     background;
//!   * a corner pixel is still background (the quad is a centered billboard, not
//!     full-screen);
//!   * the white footprint is a substantial-but-bounded fraction of the image;
//!   * the footprint is centered, and STAYS centered from a second, oblique camera
//!     angle (the camera-facing property a world-aligned quad would not have).
//!
//! Vertex-pull path: Metal (the test device) supports reading storage buffers in
//! the vertex stage, so `VfxGpuBillboardPipeline::new` builds successfully and the
//! vertex-pull draw is used directly (no compute-scatter fallback). Pipeline
//! creation failing for that reason would surface here as a panic during
//! `VfxGpuBillboardPipeline::new`.
//!
//! It writes the first frame to `tests/artifacts/gpu_billboard_render.png` for
//! human inspection. Like the sibling GPU tests it brings up a real wgpu device
//! via `try_init_gpu()` and skips cleanly when no adapter is present; on this
//! machine an adapter IS available (Metal), so it executes against real readback.

use std::path::PathBuf;
use std::sync::OnceLock;

use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::{Camera3D, Projection};
use acacia_vfx::gpu::PARTICLE_ALIVE;
use acacia_vfx::render::{build_view_uniform, VfxViewUniform};
use acacia_vfx::{
    BufferPool, MeshTriangleGpu, OverLifetimeLuts, ParticleGpu, ParticleGpuBuffers,
    ParticleVariantKey, SimParams, VfxGpuBillboardPipeline, VfxGpuPipelines,
};
use glam::{Quat, Vec3};

/// Offscreen framebuffer size. 128*4 = 512 bytes/row, a multiple of wgpu's
/// 256-byte `COPY_BYTES_PER_ROW_ALIGNMENT`, so the copy needs no row padding.
const SIZE: u32 = 128;

/// Color target format: 8-bit sRGB for directly-readable RGBA8 pixels. The GPU
/// billboard pipeline is fully format-parameterized (`VfxGpuBillboardPipeline::new`
/// takes the format), so this exercises the exact same shader + bind groups.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Depth format: matches the production `RenderTargetSettings` default
/// (`Depth32Float`). A depth attachment is required because the billboard
/// pipeline declares a depth-stencil state.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Set to true by a chained panic hook when any test panics. The `atexit`
/// teardown hard-exits to dodge a wgpu teardown SIGSEGV, so it must consult this
/// to avoid reporting a failed run as a success.
static TEST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bring up a real GPU device once for the whole test binary, or `None` when no
/// adapter is available. Mirrors `gpu_compute.rs` / `gpu_render.rs` verbatim,
/// including the `atexit` poll-and-destroy cleanup that avoids an intermittent
/// exit SIGSEGV (and reports a real test failure as a non-zero exit).
fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            let prev = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                TEST_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                prev(info);
            }));
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                let status = if TEST_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                    101
                } else {
                    0
                };
                unsafe { _exit(status) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping VFX GPU billboard render test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping VFX GPU billboard render test: {e}");
            None
        }
    })
    .as_ref()
}

// ---------------------------------------------------------------------------
// Camera3D helpers (identical to gpu_render.rs)
// ---------------------------------------------------------------------------

/// Square perspective camera (aspect 1.0 for the square framebuffer).
fn test_camera() -> Camera3D {
    Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_3,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
}

/// A `GlobalTransform` for a camera at `eye` looking at the origin, up +Y. The
/// engine derives the view from the transform's *world* rotation as
/// `forward = rotation * +Z`.
fn camera_looking_at_origin(eye: Vec3) -> GlobalTransform3D {
    let forward = (Vec3::ZERO - eye).normalize();
    let world_rot = Quat::look_at_rh(eye, Vec3::ZERO, Vec3::Y).conjugate()
        * Quat::from_rotation_y(std::f32::consts::PI);
    let facing = world_rot * Vec3::Z;
    assert!(
        facing.dot(forward) > 0.999,
        "camera world rotation must look at the origin: facing {facing:?}, want {forward:?}"
    );
    GlobalTransform3D {
        position: eye,
        rotation: world_rot,
        scale: Vec3::ONE,
    }
}

// ---------------------------------------------------------------------------
// Framebuffer decode + assertions
// ---------------------------------------------------------------------------

/// One decoded RGBA8 pixel.
#[derive(Clone, Copy, Debug)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

/// A decoded framebuffer: `SIZE * SIZE` RGBA8 pixels, row-major, top row first.
struct Frame {
    pixels: Vec<Rgba>,
}

impl Frame {
    fn at(&self, x: u32, y: u32) -> Rgba {
        self.pixels[(y * SIZE + x) as usize]
    }

    /// Whether a pixel reads as "clearly white": every channel high. Tolerant of
    /// sRGB rounding and edge antialiasing.
    fn is_white(p: Rgba) -> bool {
        p.r > 180 && p.g > 180 && p.b > 180
    }

    /// Count clearly-white pixels (the particle footprint over black).
    fn white_pixel_count(&self) -> usize {
        self.pixels.iter().filter(|p| Self::is_white(**p)).count()
    }

    /// Centroid (in pixels) of the clearly-white pixels, or `None` if there are
    /// none. Used to confirm the footprint stays centered.
    fn white_centroid(&self) -> Option<(f32, f32)> {
        let mut sx = 0.0f64;
        let mut sy = 0.0f64;
        let mut n = 0u64;
        for y in 0..SIZE {
            for x in 0..SIZE {
                if Self::is_white(self.at(x, y)) {
                    sx += x as f64;
                    sy += y as f64;
                    n += 1;
                }
            }
        }
        if n == 0 {
            None
        } else {
            Some(((sx / n as f64) as f32, (sy / n as f64) as f32))
        }
    }
}

// ---------------------------------------------------------------------------
// GPU compute setup: spawn particles into a real buffer set (mirrors gpu_compute)
// ---------------------------------------------------------------------------

/// Per-emitter buffer capacity for the test.
const CAPACITY: u32 = 64;
/// Frame delta. With speed 0 the particles never move; dt only ages them.
const DT: f32 = 0.01;
/// Long lifetime so every spawned particle persists across the frames under test.
const LIFETIME: f32 = 1_000.0;

/// Build a `SimParams` for one spawn frame: a point emitter at the origin, speed
/// range `[0, 0]` so spawned particles stay at the origin, fixed long lifetime.
fn spawn_params(spawn_count: u32, elapsed: f32) -> SimParams {
    SimParams {
        capacity: CAPACITY,
        spawn_count,
        delta_time: DT,
        elapsed,
        // speed in x/y (0,0 => no motion), lifetime in z/w.
        speed_lifetime_range: [0.0, 0.0, LIFETIME, LIFETIME],
        spawn_base_seed: 0x5EED_1234,
        emitter_position: [0.0, 0.0, 0.0],
        // The spawn kernel now AUTHORS color/size/rotation from these fields
        // (it no longer hardcodes white/1.0). Set the CPU spawn defaults
        // explicitly so this draws the same white, size-1 billboards as before
        // (the `..Default::default()` below would zero them — black, size 0).
        start_color: [1.0, 1.0, 1.0, 1.0],
        start_size: 1.0,
        start_rotation: 0.0,
        ..Default::default()
    }
}

/// Record one production frame (record_emitter_frame + submit) against `buffers`.
fn run_frame(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    buffers: &ParticleGpuBuffers,
    params: &SimParams,
) {
    use wgpu::util::DeviceExt;
    let device = gpu.device();
    let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.params"),
        contents: bytemuck::bytes_of(params),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    // Non-MeshSurface emitter: bind a 1-element dummy mesh buffer (the kernel
    // never reads it since mesh_triangle_count == 0).
    let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.mesh_triangles.dummy"),
        contents: bytemuck::bytes_of(&MeshTriangleGpu::default()),
        usage: wgpu::BufferUsages::STORAGE,
    });
    // No over-lifetime modifier: a zeroed LUT uniform for the sim pass binding 2
    // (the base variant never samples it).
    let luts = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.sim_luts.dummy"),
        contents: bytemuck::bytes_of(&OverLifetimeLuts::default()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.compute_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());
}

/// Read back `indirect_args.instance_count` (the alive count the indirect draw
/// uses) to sanity-check the compute path before rendering.
fn read_instance_count(gpu: &GpuDevice, buffers: &ParticleGpuBuffers) -> u32 {
    let device = gpu.device();
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.args_staging"),
        size: 5 * 4,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.args_copy"),
    });
    encoder.copy_buffer_to_buffer(&buffers.indirect_args, 0, &staging, 0, 5 * 4);
    gpu.submit(encoder.finish());
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, u32>(&data)[1]
}

/// Read back the live particles from the in-place write buffer (`read_write().1`),
/// to assert what the draw will pull (all at the origin, white, alive).
fn read_live_particles(gpu: &GpuDevice, buffers: &ParticleGpuBuffers) -> Vec<ParticleGpu> {
    let device = gpu.device();
    let len_bytes = (std::mem::size_of::<ParticleGpu>() * CAPACITY as usize) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.particle_staging"),
        size: len_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.particle_copy"),
    });
    encoder.copy_buffer_to_buffer(buffers.read_write().1, 0, &staging, 0, len_bytes);
    gpu.submit(encoder.finish());
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, ParticleGpu>(&data)
        .iter()
        .copied()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .collect()
}

include!("gpu_billboard_render_cases/draw.rs");
include!("gpu_billboard_render_cases/color_lifetime.rs");
