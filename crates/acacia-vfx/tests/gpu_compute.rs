//! GPU compute integration tests for the particle pipeline (spec §10).
//!
//! Unlike the unit tests (which cover the CPU-side math, buffer pool, budget,
//! and a device-less naga parse of the WGSL), these tests build the *real*
//! compute pipelines from `shaders/vfx/particle_*.wgsl` and run them on a wgpu
//! device, then map and read back the result buffers to assert correctness on
//! actual hardware.
//!
//! Two properties are verified:
//!
//! 1. **Compaction** (the core spec phase gate): after the compact pass, the
//!    indirect draw args' `instance_count` equals the number of live particles,
//!    and `alive_indices[0..N]` reference exactly the alive slots. This also
//!    proves the 4-storage-buffer-limit fix: the compact bind-group layout would
//!    fail to create against the engine's downlevel limits
//!    (`maxStorageBuffersPerShaderStage = 4`) if the pass still bound five.
//! 2. **Simulation**: the base `particle_sim` variant ages particles and
//!    integrates `position += velocity * dt`.
//!
//! Every GPU-dependent test starts with `try_init_gpu()` and skips cleanly on
//! headless CI without an adapter (mirrors `acacia_gpu`'s own test gate). When an
//! adapter IS present the tests execute and assert against real readback.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use acacia_gpu::{GpuDevice, GpuError};
use acacia_vfx::gpu::buffers::free_list_seed_contents;
use acacia_vfx::gpu::variant::{
    MOD_COLOR_OVER_LIFETIME, MOD_SIZE_OVER_LIFETIME, MOD_VELOCITY_OVER_LIFETIME,
};
use acacia_vfx::gpu::{
    PARTICLE_ALIVE, PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC, PARTICLE_COMPACT_SRC,
    PARTICLE_SIM_SRC,
};
use acacia_vfx::{
    BufferPool, MeshSampleData, MeshTriangleGpu, OverLifetimeLuts, ParticleGpu, ParticleGpuBuffers,
    ParticleVariantKey, ShapeKind, SimParams, VfxGpuPipelines, LUT_TAPS,
};

/// Set to true by a chained panic hook when any test panics. The `atexit`
/// teardown below hard-exits to dodge a wgpu teardown SIGSEGV, so it must
/// consult this to avoid reporting a failed run as a success.
static TEST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bring up a real GPU device once for the whole test binary, or `None` when no
/// adapter is available (so headless CI skips instead of failing). Mirrors the
/// `try_init_gpu` gate used by `acacia-gpu`'s integration tests, including the
/// `atexit` poll-and-destroy cleanup that avoids an intermittent exit SIGSEGV.
fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            // A test failure surfaces as a panic; record it (chaining libtest's
            // hook so output capture still works) so destroy_gpu can exit
            // non-zero instead of masking the failure.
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
            eprintln!("skipping VFX GPU compute test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping VFX GPU compute test: {e}");
            None
        }
    })
    .as_ref()
}

/// Preprocess one embedded kernel for `defines` (resolving the shared
/// `#import "vfx/particle_common.wgsl"`) and build a shader module. This is the
/// same preprocessing path `VfxGpuPipelines` uses in production.
fn shader_module(
    device: &wgpu::Device,
    path: &str,
    src: &str,
    defines: &[&str],
) -> wgpu::ShaderModule {
    let mut provider = acacia_shader::InMemorySourceProvider::new();
    provider.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
    let define_set: BTreeSet<String> = defines.iter().map(|s| s.to_string()).collect();
    let wgsl = acacia_shader::preprocess(path, src, &define_set, &provider)
        .expect("preprocess embedded kernel")
        .wgsl;
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(path),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn create_buffer(
    device: &wgpu::Device,
    label: &str,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage,
    })
}

/// A 1-element dummy mesh-triangle storage buffer for the spawn pass's mesh
/// binding (slot 3). Non-`MeshSurface` spawns bind this so the bind-group layout
/// is uniform; the kernel never reads it (`mesh_triangle_count == 0`).
fn dummy_mesh_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    create_buffer(
        device,
        "test.mesh_triangles.dummy",
        bytemuck::bytes_of(&MeshTriangleGpu::default()),
        wgpu::BufferUsages::STORAGE,
    )
}

/// A zeroed over-lifetime LUT uniform for the sim pass's binding 2. Used by tests
/// whose effect has no over-lifetime modifier (the base variant never samples it);
/// over-lifetime tests upload a baked `OverLifetimeLuts` instead.
fn dummy_luts_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    create_buffer(
        device,
        "test.sim_luts.dummy",
        bytemuck::bytes_of(&OverLifetimeLuts::default()),
        wgpu::BufferUsages::UNIFORM,
    )
}

/// Copy `buffer` (which must be COPY_SRC) into a fresh MAP_READ staging buffer,
/// submit, block until mapped, and return the bytes as `u32`s.
fn readback_u32(gpu: &GpuDevice, buffer: &wgpu::Buffer, len_bytes: u64) -> Vec<u32> {
    let device = gpu.device();
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.particles.test.staging"),
        size: len_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia.particles.test.copy"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, len_bytes);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, u32>(&data).to_vec()
}

fn readback_particles(gpu: &GpuDevice, buffer: &wgpu::Buffer, count: usize) -> Vec<ParticleGpu> {
    let device = gpu.device();
    let len_bytes = (std::mem::size_of::<ParticleGpu>() * count) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.particles.test.particle_staging"),
        size: len_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia.particles.test.particle_copy"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, len_bytes);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, ParticleGpu>(&data).to_vec()
}

/// A live particle at a given slot (age below lifetime), with a deterministic
/// position/velocity so the sim integration is checkable.
fn alive_particle(slot: u32) -> ParticleGpu {
    ParticleGpu {
        position: [slot as f32, 0.0, 0.0],
        age: 0.5,
        velocity: [1.0, 2.0, 3.0],
        lifetime: 10.0,
        color: [1.0, 1.0, 1.0, 1.0],
        size: 1.0,
        rotation: 0.0,
        seed: slot,
        flags: PARTICLE_ALIVE,
    }
}

/// A dead slot (age >= lifetime, alive flag cleared).
fn dead_particle() -> ParticleGpu {
    ParticleGpu {
        lifetime: 1.0,
        age: 2.0,
        ..Default::default()
    }
}

include!("gpu_compute_cases/compact.rs");
include!("gpu_compute_cases/lifecycle.rs");
include!("gpu_compute_cases/inheritance.rs");
include!("gpu_compute_cases/effect_rng.rs");
include!("gpu_compute_cases/shapes.rs");
include!("gpu_compute_cases/mesh.rs");
include!("gpu_compute_cases/authored.rs");
include!("gpu_compute_cases/lifetime.rs");

// ---------------------------------------------------------------------------
// 1. Compaction on real hardware (the spec phase gate + 4-buffer-limit fix)
// ---------------------------------------------------------------------------
