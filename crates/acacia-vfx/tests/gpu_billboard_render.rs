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
/// `forward = rotation * -Z`, so the camera world rotation is the conjugate of
/// glam's world-to-view `look_at` rotation.
fn camera_looking_at_origin(eye: Vec3) -> GlobalTransform3D {
    let forward = (Vec3::ZERO - eye).normalize();
    let world_rot = Quat::look_at_rh(eye, Vec3::ZERO, Vec3::Y).conjugate();
    let facing = world_rot * Vec3::NEG_Z;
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

// ---------------------------------------------------------------------------
// Render + readback (mirrors the production VfxGpuRenderFeature draw)
// ---------------------------------------------------------------------------

/// Persistent GPU draw objects, built once: the production billboard pipeline and
/// the per-frame view uniform buffer + its `@group(0)` bind group. The view bind
/// group uses the pipeline's own `view_layout` — byte-identical to the layout the
/// CPU billboard's `VfxViewBuffer` uses in production.
struct DrawState {
    billboard: VfxGpuBillboardPipeline,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
}

/// Render one frame of `buffers`'s GPU particles through the indirect billboard
/// draw with the given view uniform, then read the color target back as RGBA8.
/// This mirrors `VfxGpuRenderFeature::build`'s execute body exactly: bind the
/// pipeline + unit quad + shared view bind group, build the per-emitter
/// `@group(1)` storage bind group (particles = `read_write().1`, alive_indices),
/// and `draw_indexed_indirect(&indirect_args, 0)`.
fn render_gpu_billboards(
    gpu: &GpuDevice,
    draw: &DrawState,
    buffers: &ParticleGpuBuffers,
    uniform: &VfxViewUniform,
) -> Frame {
    let device = gpu.device();
    let queue = gpu.queue();

    // Upload the view uniform for this frame (the shared camera basis).
    queue.write_buffer(&draw.view_buffer, 0, bytemuck::bytes_of(uniform));

    // The per-emitter @group(1): the IN-PLACE particle buffer the compute path
    // wrote (read_write().1) + the compacted alive-slot list.
    let storage_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.storage_bg"),
        layout: &draw.billboard.storage_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buffers.read_write().1.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: buffers.alive_indices.as_entire_binding(),
            },
        ],
    });

    // Offscreen color + depth targets.
    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.gpu_bb.color_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test.gpu_bb.depth_target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.render_encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test.gpu_bb.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Opaque black background.
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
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

        pass.set_pipeline(&draw.billboard.pipeline);
        pass.set_vertex_buffer(0, draw.billboard.quad_vertex_buffer.slice(..));
        pass.set_index_buffer(
            draw.billboard.quad_index_buffer.slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.set_bind_group(0, &draw.view_bind_group, &[]);
        pass.set_bind_group(1, &storage_bg, &[]);
        // The indirect draw: 6 quad indices, `instance_count` (the GPU-written
        // alive count) instances, each pulled from the storage buffers.
        pass.draw_indexed_indirect(&buffers.indirect_args, 0);
    }

    // Copy color target -> mappable staging buffer (rows already 256-aligned).
    let bytes_per_row = SIZE * 4;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.readback"),
        size: (bytes_per_row * SIZE) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(SIZE),
            },
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();

    let mut pixels = Vec::with_capacity((SIZE * SIZE) as usize);
    for chunk in data.chunks_exact(4) {
        pixels.push(Rgba {
            r: chunk[0],
            g: chunk[1],
            b: chunk[2],
            a: chunk[3],
        });
    }
    Frame { pixels }
}

/// Write a decoded frame to a PNG for human inspection. Returns the path. The
/// `tests/artifacts/` dir is gitignored (regenerated by the GPU render tests).
fn write_png(frame: &Frame) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("artifacts");
    std::fs::create_dir_all(&dir).expect("create artifacts dir");
    let path = dir.join("gpu_billboard_render.png");
    let mut buf = image::RgbaImage::new(SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = frame.at(x, y);
            buf.put_pixel(x, y, image::Rgba([p.r, p.g, p.b, p.a]));
        }
    }
    buf.save(&path).expect("write gpu_billboard_render.png");
    path
}

// ---------------------------------------------------------------------------
// The test
// ---------------------------------------------------------------------------

#[test]
fn gpu_particles_render_via_indirect_billboard_draw_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    // --- Compute: spawn live particles via the real production path ----------
    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // A few frames of spawning. Each spawns a handful at the origin (speed 0 ->
    // they stay put); they persist (long lifetime), so the compacted alive list +
    // indirect_args.instance_count grow via the exact kernels that ship.
    let spawns = [6u32, 5, 4];
    let mut elapsed = 0.0f32;
    for &n in &spawns {
        elapsed += DT;
        run_frame(gpu, &pipelines, &buffers, &spawn_params(n, elapsed));
    }
    let expected_alive: u32 = spawns.iter().sum();

    // Sanity-check the compute output the indirect draw will consume: the GPU
    // produced the alive count, and the live particles are white, size 1, at the
    // origin (so the draw is a clean centered white footprint).
    let instance_count = read_instance_count(gpu, &buffers);
    assert_eq!(
        instance_count, expected_alive,
        "indirect_args.instance_count must equal the spawned-and-persisted count \
         ({expected_alive}) produced by record_emitter_frame"
    );
    let live = read_live_particles(gpu, &buffers);
    assert_eq!(live.len(), expected_alive as usize, "live particle count");
    for p in &live {
        assert_eq!(p.position, [0.0, 0.0, 0.0], "speed 0 => particle at origin");
        assert_eq!(p.color, [1.0, 1.0, 1.0, 1.0], "spawn kernel inits white");
        assert!((p.size - 1.0).abs() < 1e-6, "spawn kernel inits size 1.0");
    }

    // --- Build the production draw pipeline (vertex-pull) --------------------
    // If Metal could not read storage buffers in the vertex stage, this call
    // would fail here; it succeeds, so the vertex-pull path is used (no fallback).
    let billboard = VfxGpuBillboardPipeline::new(gpu, COLOR_FORMAT, DEPTH_FORMAT, 1);
    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.view_bg"),
        layout: &billboard.view_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });
    let draw = DrawState {
        billboard,
        view_buffer,
        view_bind_group,
    };

    let camera = test_camera();
    let total = (SIZE * SIZE) as usize;
    let mid = SIZE as f32 / 2.0;

    // --- Frame 1: camera on +Z looking at the origin ------------------------
    // Eye distance 3.0: a size-1.0 quad at the origin covers a comfortable,
    // bounded fraction of the 60deg-FOV frame.
    let xf_front = camera_looking_at_origin(Vec3::new(0.0, 0.0, 3.0));
    let uniform_front = build_view_uniform(&camera, &xf_front, 0.0);
    let frame = render_gpu_billboards(gpu, &draw, &buffers, &uniform_front);

    // Write the artifact before asserting, so a failing run still leaves an image.
    let png_path = write_png(&frame);
    eprintln!("gpu billboard render artifact: {}", png_path.display());

    // (a) Center pixel is the particle color (white), opaque, not background.
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        Frame::is_white(center),
        "center pixel must be the particle color white (got {center:?})"
    );
    assert!(
        center.a > 200,
        "center pixel must be opaque (got {center:?})"
    );

    // (b) A corner pixel is still the cleared black background (centered quad).
    let corner = frame.at(2, 2);
    assert!(
        corner.r < 40 && corner.g < 40 && corner.b < 40,
        "corner pixel must remain background black (got {corner:?})"
    );

    // (c) The white footprint is substantial but NOT nearly full-screen: bounds
    //     the rendered billboard size (proves it is a centered billboard).
    let white = frame.white_pixel_count();
    let frac = white as f64 / total as f64;
    assert!(
        frac > 0.05,
        "white footprint too small: {white}/{total} = {frac:.3} (indirect draw rendered nothing?)"
    );
    assert!(
        frac < 0.90,
        "white footprint nearly full-screen: {white}/{total} = {frac:.3} (quad is not a centered billboard?)"
    );

    // (d) The footprint is centered around the framebuffer middle.
    let (cx, cy) = frame.white_centroid().expect("some white pixels");
    assert!(
        (cx - mid).abs() < 12.0 && (cy - mid).abs() < 12.0,
        "white footprint must be centered: centroid ({cx:.1}, {cy:.1}), want ~({mid}, {mid})"
    );

    // --- Frame 2: camera-facing check from an oblique angle -----------------
    // Move the camera off-axis but keep it aimed at the origin. A camera-facing
    // billboard still presents flat to the viewer, so the center stays covered
    // and the footprint stays centered. A world-aligned quad would foreshorten.
    let xf_angled = camera_looking_at_origin(Vec3::new(2.0, 0.0, 2.5));
    let uniform_angled = build_view_uniform(&camera, &xf_angled, 0.0);
    let frame2 = render_gpu_billboards(gpu, &draw, &buffers, &uniform_angled);

    let center2 = frame2.at(SIZE / 2, SIZE / 2);
    assert!(
        Frame::is_white(center2),
        "from a rotated camera the billboard center must still be white (got {center2:?})"
    );
    let white2 = frame2.white_pixel_count();
    let frac2 = white2 as f64 / total as f64;
    assert!(
        frac2 > 0.05,
        "camera-facing billboard footprint too small from angle: {white2}/{total} = {frac2:.3}"
    );
    let (cx2, cy2) = frame2
        .white_centroid()
        .expect("some white pixels from angle");
    assert!(
        (cx2 - mid).abs() < 16.0 && (cy2 - mid).abs() < 16.0,
        "camera-facing footprint must stay centered from angle: centroid ({cx2:.1}, {cy2:.1})"
    );

    eprintln!(
        "gpu_particles_render_via_indirect_billboard_draw_on_gpu: ran on {:?}; \
         instance_count={instance_count}; frame1 center={:?} white_frac={:.3} \
         centroid=({:.1},{:.1}); frame2 center={:?} white_frac={:.3} centroid=({:.1},{:.1})",
        gpu.adapter_info().backend,
        (center.r, center.g, center.b, center.a),
        frac,
        cx,
        cy,
        (center2.r, center2.g, center2.b, center2.a),
        frac2,
        cx2,
        cy2,
    );
}

// ---------------------------------------------------------------------------
// Color-over-lifetime: the indirect draw renders the per-particle GPU color
// ---------------------------------------------------------------------------
//
// The spawn kernel authors the start color and the sim shader overwrites it from
// the baked color-over-lifetime gradient LUT keyed on `life_t = age / lifetime`.
// This test spawns particles at the origin, ages them (over several sim frames
// with spawn_count = 0 after the first) to a known `life_t`, then renders through
// the SAME production indirect-billboard draw and asserts the framebuffer shows
// the gradient color at that `life_t` — not the white the old hardcoded spawn /
// fake-color stand-in produced. An OPAQUE gradient is used so the straight-alpha
// composite over black reproduces the particle RGB directly (independent of how
// many identical-color billboards overlap).

/// Record one frame with a chosen sim variant + baked LUT buffer (the
/// color-over-lifetime analogue of [`run_frame`], which always uses the base
/// variant + a zeroed LUT).
fn run_frame_with_luts(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    buffers: &ParticleGpuBuffers,
    params: &SimParams,
    variant: &ParticleVariantKey,
    luts: &OverLifetimeLuts,
) {
    use wgpu::util::DeviceExt;
    let device = gpu.device();
    let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.params"),
        contents: bytemuck::bytes_of(params),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let sim_pipeline = pipelines
        .sim_pipeline(variant)
        .expect("requested sim variant must be built before run_frame_with_luts");
    let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.mesh.dummy"),
        contents: bytemuck::bytes_of(&MeshTriangleGpu::default()),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let luts_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.luts"),
        contents: bytemuck::bytes_of(luts),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.colt.compute_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        buffers,
        &params_buf,
        &mesh,
        &luts_buf,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());
}

#[test]
fn gpu_color_over_lifetime_renders_sampled_color_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{CurveKey, Gradient};
    use glam::Vec4;

    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    // Opaque red -> blue gradient. At life_t = 0.5 the color is (0.5, 0, 0.5)
    // (purple): R and B significant, G ~0 — clearly NOT the white the old path
    // rendered. Opaque (alpha 1) so the composite over black is the particle RGB.
    let gradient = Gradient::from_keys(vec![
        CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
        CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::ColorOverLifetime {
            gradient: gradient.clone(),
        }],
        ..Default::default()
    };
    let variant = ParticleVariantKey::from_modifiers(&effect.modifiers);
    let luts = OverLifetimeLuts::from_effect(&effect);

    let mut pipelines = VfxGpuPipelines::new(gpu);
    pipelines.ensure_sim_variant(device, &variant);

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // Spawn N at the origin (speed 0) on frame 1 only, then age them with spawn-0
    // sim frames. With the file's DT = 0.01 and LIFETIME = 0.1, five total frames
    // age the cohort to age == 5*DT == 0.05, i.e. life_t == 0.5 — the gradient
    // midpoint (purple). The lifetime is local (the spawned particles persist all
    // five frames: they only die once age >= lifetime, which is after frame 10).
    const N: u32 = 12;
    const LIFETIME: f32 = 0.1;
    let lifetime_range = [0.0, 0.0, LIFETIME, LIFETIME]; // speed 0 => stay at origin
    let mk_params = |spawn_count: u32, elapsed: f32| SimParams {
        capacity: CAPACITY,
        spawn_count,
        delta_time: DT,
        elapsed,
        speed_lifetime_range: lifetime_range,
        spawn_base_seed: 0x5EED_1234,
        emitter_position: [0.0, 0.0, 0.0],
        // Spawn authored white; the color-over-lifetime block overwrites it each
        // sim frame, so the rendered color comes from the gradient, not this.
        start_color: [1.0, 1.0, 1.0, 1.0],
        start_size: 1.0,
        ..Default::default()
    };
    // 5 frames: spawn N on frame 1 only, then age. age after frame k == k * DT, so
    // frame 5 -> age 0.05 -> life_t 0.5 (with LIFETIME 0.1).
    let mut elapsed = 0.0f32;
    for frame in 1..=5u32 {
        elapsed += DT;
        let spawn = if frame == 1 { N } else { 0 };
        run_frame_with_luts(
            gpu,
            &pipelines,
            &buffers,
            &mk_params(spawn, elapsed),
            &variant,
            &luts,
        );
    }

    // Sanity: the live particles carry the sampled gradient color (~purple at 0.5),
    // not white.
    let live = read_live_particles(gpu, &buffers);
    assert_eq!(live.len(), N as usize, "all spawned particles alive");
    let expected = gradient.sample(0.5); // (0.5, 0, 0.5, 1)
    for p in &live {
        // age == 5*DT == 0.05; life_t == age / LIFETIME == 0.05 / 0.1 == 0.5.
        assert!(
            (p.age - 0.05).abs() < 1e-4,
            "cohort aged to life_t 0.5 (age 0.05), got age {}",
            p.age
        );
        for c in 0..4 {
            assert!(
                (p.color[c] - expected[c]).abs() < 0.05,
                "particle color ch{c} {} must match gradient(0.5) {} (not white)",
                p.color[c],
                expected[c]
            );
        }
    }

    // Render through the production indirect billboard draw.
    let billboard = VfxGpuBillboardPipeline::new(gpu, COLOR_FORMAT, DEPTH_FORMAT, 1);
    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.colt.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.colt.view_bg"),
        layout: &billboard.view_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });
    let draw = DrawState {
        billboard,
        view_buffer,
        view_bind_group,
    };
    let camera = test_camera();
    let xf = camera_looking_at_origin(Vec3::new(0.0, 0.0, 3.0));
    let uniform = build_view_uniform(&camera, &xf, 0.0);
    let frame = render_gpu_billboards(gpu, &draw, &buffers, &uniform);

    // The center pixel must be the gradient color at life_t 0.5 (purple), NOT
    // white: R and B are high, G is near zero. sRGB8 of (0.5, 0, 0.5) is ~(188, 0,
    // 188); allow generous rounding/AA headroom but require G clearly low (the bit
    // that proves the per-particle GPU color is being rendered, not white).
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        center.r > 120,
        "center R must be high (red+blue mix), got {center:?}"
    );
    assert!(
        center.b > 120,
        "center B must be high (red+blue mix), got {center:?}"
    );
    assert!(
        center.g < 60,
        "center G must be LOW (gradient color at 0.5, not white): got {center:?}"
    );
    assert!(
        !Frame::is_white(center),
        "center must NOT be white (proves over-lifetime color overwrote the spawn \
         white): got {center:?}"
    );
    assert!(
        center.a > 200,
        "opaque gradient => opaque pixel: {center:?}"
    );

    eprintln!(
        "gpu_color_over_lifetime_renders_sampled_color_on_gpu: ran on {:?}; center \
         pixel = {:?} (gradient(0.5) ~ purple, NOT white)",
        gpu.adapter_info().backend,
        (center.r, center.g, center.b, center.a),
    );
}
