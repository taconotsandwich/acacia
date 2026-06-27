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

// ---------------------------------------------------------------------------
// 1. Compaction on real hardware (the spec phase gate + 4-buffer-limit fix)
// ---------------------------------------------------------------------------

#[test]
fn compact_pass_counts_alive_and_fills_indices_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    const CAPACITY: u32 = 64;
    // Seed a non-contiguous set of alive slots so a correct compaction has to
    // actually scan and append (not just trust slot order).
    let alive_slots: [u32; 5] = [2, 7, 8, 30, 63];

    let mut particles = vec![dead_particle(); CAPACITY as usize];
    for &slot in &alive_slots {
        particles[slot as usize] = alive_particle(slot);
    }

    let particle_buf = create_buffer(
        device,
        "particles",
        bytemuck::cast_slice(&particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // alive_indices: CAPACITY u32 slots, pre-filled with a sentinel so we can
    // tell which entries the kernel actually wrote.
    let alive_indices_buf = create_buffer(
        device,
        "alive_indices",
        bytemuck::cast_slice(&vec![u32::MAX; CAPACITY as usize]),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // dead_indices: [0] is the free-slot count header; [1..=CAPACITY] are slots.
    // Start the header at 0 so the compact pass pushes dead slots from scratch.
    let dead_indices_buf = create_buffer(
        device,
        "dead_indices",
        bytemuck::cast_slice(&vec![0u32; CAPACITY as usize + 1]),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // indirect_args: 5 u32 DrawIndexedIndirect fields. Seed with garbage; the
    // cs_reset pass must overwrite them (instance_count starts the atomic count).
    let indirect_args_buf = create_buffer(
        device,
        "indirect_args",
        bytemuck::cast_slice(&[111u32, 222u32, 333u32, 444u32, 555u32]),
        wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
    );

    let params = SimParams {
        capacity: CAPACITY,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Compact bind-group layout: 4 storage buffers (within the downlevel limit).
    // Creating this against the engine's downlevel device is itself the
    // 4-buffer-limit assertion — a 5-storage layout would error here.
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("compact_test_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, true),  // particles (read)
            storage_entry(2, false), // alive_indices
            storage_entry(3, false), // dead_indices
            storage_entry(4, false), // indirect_args
        ],
    });
    let module = shader_module(
        device,
        "vfx/particle_compact.wgsl",
        PARTICLE_COMPACT_SRC,
        &[],
    );
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("compact_test_pl"),
        bind_group_layouts: &[&layout],
        immediate_size: 0,
    });
    let make_pipeline = |entry: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        })
    };
    let reset_pipeline = make_pipeline("cs_reset");
    let compact_pipeline = make_pipeline("cs_main");

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("compact_test_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: alive_indices_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: dead_indices_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: indirect_args_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("compact_test_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("compact_test_pass"),
            timestamp_writes: None,
        });
        // Reset first (one thread), then one thread per slot. Same-pass dispatch
        // ordering makes the reset's writes visible to the append.
        pass.set_pipeline(&reset_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);

        pass.set_pipeline(&compact_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(CAPACITY.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    // --- indirect_args.instance_count (field 1) must equal the alive count ---
    let args = readback_u32(gpu, &indirect_args_buf, 5 * 4);
    assert_eq!(args[0], 6, "index_count must be the 6 quad indices");
    assert_eq!(
        args[1] as usize,
        alive_slots.len(),
        "instance_count after compact must equal the live particle count"
    );
    assert_eq!(args[2], 0, "first_index");
    assert_eq!(args[3], 0, "base_vertex");
    assert_eq!(args[4], 0, "first_instance");

    // --- alive_indices[0..N] must reference exactly the alive slots ---
    let indices = readback_u32(gpu, &alive_indices_buf, CAPACITY as u64 * 4);
    let mut written: Vec<u32> = indices[..alive_slots.len()].to_vec();
    written.sort_unstable();
    assert_eq!(
        written,
        alive_slots.to_vec(),
        "compacted alive_indices must list exactly the alive slot indices"
    );
    // Entries beyond the alive count must be untouched (still the sentinel).
    for (i, &v) in indices.iter().enumerate().skip(alive_slots.len()) {
        assert_eq!(
            v,
            u32::MAX,
            "alive_indices[{i}] past the count must be untouched"
        );
    }

    // --- dead_indices: header counts every non-alive slot ---
    let dead = readback_u32(gpu, &dead_indices_buf, (CAPACITY as u64 + 1) * 4);
    assert_eq!(
        dead[0] as usize,
        CAPACITY as usize - alive_slots.len(),
        "dead free-list header must count every dead slot"
    );

    eprintln!(
        "compact_pass_counts_alive_and_fills_indices_on_gpu: ran on {:?}; \
         instance_count={} (expected {}), dead_count={}",
        gpu.adapter_info().backend,
        args[1],
        alive_slots.len(),
        dead[0],
    );
}

// ---------------------------------------------------------------------------
// 2. Base simulate variant ages + integrates position on real hardware
// ---------------------------------------------------------------------------

#[test]
fn sim_base_variant_advances_position_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    const CAPACITY: u32 = 8;
    let mut particles = vec![dead_particle(); CAPACITY as usize];
    // One alive particle at slot 3 with a known velocity.
    particles[3] = alive_particle(3);
    let start = particles[3];

    let particle_buf = create_buffer(
        device,
        "sim_particles",
        bytemuck::cast_slice(&particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );

    let dt = 0.25_f32;
    let params = SimParams {
        capacity: CAPACITY,
        delta_time: dt,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "sim_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Sim bind-group layout: uniform + one read_write storage (particles).
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sim_test_bgl"),
        entries: &[uniform_entry(0), storage_entry(1, false)],
    });
    let module = shader_module(device, "vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &[]);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sim_test_pl"),
        bind_group_layouts: &[&layout],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("sim_test"),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sim_test_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sim_test_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("sim_test_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(CAPACITY.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    let out = readback_particles(gpu, &particle_buf, CAPACITY as usize);
    let p = out[3];

    // Base variant (no modifiers): age += dt, then position += velocity * dt.
    let eps = 1e-5_f32;
    assert!(
        (p.age - (start.age + dt)).abs() < eps,
        "age must advance by dt: got {}, expected {}",
        p.age,
        start.age + dt
    );
    for axis in 0..3 {
        let expected = start.position[axis] + start.velocity[axis] * dt;
        assert!(
            (p.position[axis] - expected).abs() < eps,
            "position[{axis}] must integrate vel*dt: got {}, expected {}",
            p.position[axis],
            expected
        );
    }
    assert_eq!(
        p.flags & PARTICLE_ALIVE,
        PARTICLE_ALIVE,
        "particle below lifetime must stay alive after one step"
    );

    eprintln!(
        "sim_base_variant_advances_position_on_gpu: ran on {:?}; pos {:?} -> {:?}",
        gpu.adapter_info().backend,
        start.position,
        p.position,
    );
}

// ---------------------------------------------------------------------------
// 3. Multi-frame production buffer path: free-list lifecycle on real hardware
// ---------------------------------------------------------------------------
//
// Unlike tests 1/2 (which build buffers directly and seed `dead_indices` by
// hand), these drive the SAME code that ships:
//   * buffers come from `ParticleGpuBuffers::acquire` (the production allocator,
//     which seeds the free list — Bug B/W3), and
//   * each frame is recorded by `VfxGpuPipelines::record_emitter_frame` (the
//     exact spawn -> sim -> reset -> compact sequence the orchestrator runs,
//     single-buffered with no ping-pong swap — Bug E/G1).
// They then read the persistent buffers back across several frames to assert the
// free-list lifecycle is correct (Bugs A/C/D).

/// Snapshot of one frame's GPU state, read back from the persistent buffers.
struct FrameReadback {
    /// `indirect_args.instance_count` (the alive count the draw would use).
    instance_count: u32,
    /// `dead_indices[0]` (free-slot count after this frame's compact rebuild).
    free_count: u32,
    /// `alive_indices[0..instance_count]` (compacted live-slot list).
    alive_list: Vec<u32>,
    /// Every particle slot `[0..capacity)` (to inspect ages / alive flags).
    particles: Vec<ParticleGpu>,
}

impl FrameReadback {
    /// Live particles (alive flag set), in slot order.
    fn live(&self) -> Vec<&ParticleGpu> {
        self.particles
            .iter()
            .filter(|p| p.flags & PARTICLE_ALIVE != 0)
            .collect()
    }
}

/// Read back the full persistent buffer set after a frame.
fn read_frame(gpu: &GpuDevice, buffers: &ParticleGpuBuffers) -> FrameReadback {
    let cap = buffers.capacity;
    let args = readback_u32(gpu, &buffers.indirect_args, 5 * 4);
    let dead = readback_u32(gpu, &buffers.dead_indices, (cap as u64 + 1) * 4);
    let alive = readback_u32(gpu, &buffers.alive_indices, cap as u64 * 4);
    let particles = readback_particles(gpu, &buffers.buffer_b, cap as usize);
    let instance_count = args[1];
    FrameReadback {
        instance_count,
        free_count: dead[0],
        alive_list: alive[..(instance_count.min(cap)) as usize].to_vec(),
        particles,
    }
}

/// Build a `SimParams` for a frame with an (effectively immortal or chosen)
/// lifetime so spawned particles persist for the frames under test.
fn frame_params(
    capacity: u32,
    spawn_count: u32,
    dt: f32,
    lifetime: f32,
    elapsed: f32,
) -> SimParams {
    SimParams {
        capacity,
        spawn_count,
        delta_time: dt,
        elapsed,
        // speed in x/y, lifetime in z/w: a fixed [L, L] makes every spawn's
        // lifetime exactly L so the test can reason about deaths precisely.
        speed_lifetime_range: [1.0, 1.0, lifetime, lifetime],
        spawn_base_seed: 0x1234_5678,
        ..Default::default()
    }
}

/// Run one production frame (record_emitter_frame + submit) against `buffers`.
fn run_frame(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    buffers: &ParticleGpuBuffers,
    params: &SimParams,
) {
    let device = gpu.device();
    let params_buf = create_buffer(
        device,
        "mf_params",
        bytemuck::bytes_of(params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mf_encoder"),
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

/// Assert the compacted alive list references exactly the live slots, with no
/// duplicates and no out-of-bounds entry (proves Bug D + the no-duplicate
/// guarantee from Bugs A/C).
fn assert_alive_list_consistent(fr: &FrameReadback, capacity: u32) {
    assert_eq!(
        fr.alive_list.len(),
        fr.instance_count as usize,
        "alive_list length must equal instance_count"
    );
    // All entries in range.
    for (i, &slot) in fr.alive_list.iter().enumerate() {
        assert!(
            slot < capacity,
            "alive_indices[{i}] = {slot} must be < capacity {capacity} (no OOB)"
        );
    }
    // No duplicates.
    let mut sorted = fr.alive_list.clone();
    sorted.sort_unstable();
    let mut deduped = sorted.clone();
    deduped.dedup();
    assert_eq!(
        sorted, deduped,
        "alive_indices must contain no duplicate slots"
    );
    // The compacted list must reference EXACTLY the slots whose flag is alive.
    let mut live_slots: Vec<u32> = fr
        .particles
        .iter()
        .enumerate()
        .filter(|(_, p)| p.flags & PARTICLE_ALIVE != 0)
        .map(|(i, _)| i as u32)
        .collect();
    live_slots.sort_unstable();
    assert_eq!(
        sorted, live_slots,
        "alive_indices[0..instance_count] must list exactly the live slots"
    );
}

#[test]
fn gpu_particles_multiframe_lifecycle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAPACITY: u32 = 64;
    const DT: f32 = 0.01;
    // Effectively immortal for the frames under test, so spawned particles
    // accumulate and age without dying (isolates the spawn/persist behavior).
    const LIFETIME: f32 = 1_000.0;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    // Production allocator: this is where Bug B's free-list seeding happens.
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // --- Bug B: a freshly acquired buffer set has the free list seeded full ---
    let seeded = readback_u32(gpu, &buffers.dead_indices, (CAPACITY as u64 + 1) * 4);
    assert_eq!(
        seeded,
        free_list_seed_contents(CAPACITY),
        "acquire() must seed dead_indices = [capacity, 0, 1, ..., capacity-1] so \
         frame 1 spawn has slots (W3)"
    );

    // --- Frame 1: spawn 10. A fresh emitter must actually emit on frame 1. ---
    let spawn1 = 10u32;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, spawn1, DT, LIFETIME, DT),
    );
    let f1 = read_frame(gpu, &buffers);
    assert_eq!(
        f1.instance_count, spawn1,
        "frame 1 must spawn exactly {spawn1} particles (seeded free list works)"
    );
    assert_eq!(
        f1.free_count,
        CAPACITY - spawn1,
        "free-list count must drop by the spawn count"
    );
    assert_alive_list_consistent(&f1, CAPACITY);
    // Each live particle was spawned this frame then simulated once: age == DT.
    for p in f1.live() {
        assert!(
            (p.age - DT).abs() < 1e-5,
            "frame-1 particle age must be one step ({DT}), got {}",
            p.age
        );
    }

    // --- Frame 2: spawn 5 more. The 10 from frame 1 must PERSIST and AGE. ---
    // (If buffers were ping-ponged/swapped — Bug E — frame 2 would bind the
    // other, empty buffer and the frame-1 particles would vanish/freeze.)
    let spawn2 = 5u32;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, spawn2, DT, LIFETIME, 2.0 * DT),
    );
    let f2 = read_frame(gpu, &buffers);
    assert_eq!(
        f2.instance_count,
        spawn1 + spawn2,
        "frame 2 alive count must be the persisted 10 plus 5 new = 15 (proves \
         particles carry across frames — Bug E)"
    );
    assert_eq!(f2.free_count, CAPACITY - (spawn1 + spawn2));
    assert_alive_list_consistent(&f2, CAPACITY);
    // Exactly `spawn1` particles aged to 2*DT (frame-1 survivors) and `spawn2`
    // are at DT (frame-2 newborns): the older cohort was not lost or frozen.
    let aged_twice = f2
        .live()
        .iter()
        .filter(|p| (p.age - 2.0 * DT).abs() < 1e-5)
        .count();
    let aged_once = f2
        .live()
        .iter()
        .filter(|p| (p.age - DT).abs() < 1e-5)
        .count();
    assert_eq!(
        aged_twice, spawn1 as usize,
        "the frame-1 cohort must have aged a second step to 2*DT"
    );
    assert_eq!(
        aged_once, spawn2 as usize,
        "the frame-2 cohort must be at one step (DT)"
    );

    // --- Frames 3..=8: keep spawning; counts stay bounded + consistent. ---
    let mut expected_alive = spawn1 + spawn2;
    let mut elapsed = 2.0 * DT;
    for frame in 3..=8u32 {
        let spawn = 4u32;
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, spawn, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        expected_alive += spawn;
        assert_eq!(
            fr.instance_count, expected_alive,
            "frame {frame}: alive count must grow by the spawn count each frame"
        );
        // The defining free-list invariant: free + alive == capacity, and the
        // free count NEVER exceeds capacity (proves Bug A — the count is reset
        // and rebuilt each frame, not accumulated unbounded).
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "frame {frame}: free_count + alive_count must always equal capacity"
        );
        assert!(
            fr.free_count <= CAPACITY,
            "frame {frame}: free_count {} must never exceed capacity {CAPACITY} \
             (Bug A: no unbounded free-list growth)",
            fr.free_count
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    eprintln!(
        "gpu_particles_multiframe_lifecycle_on_gpu: ran on {:?}; \
         final alive={} free={} (capacity {CAPACITY})",
        gpu.adapter_info().backend,
        expected_alive,
        CAPACITY - expected_alive,
    );
}

#[test]
fn gpu_particles_recycle_and_overpop_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAPACITY: u32 = 16;
    const DT: f32 = 0.1;
    // Short lifetime: a particle spawned this frame is simulated to age == DT
    // this frame, then dies next frame (age 2*DT >= 0.15), so its slot returns to
    // the free list and must be recycled — exercising the push/pop round trip.
    const LIFETIME: f32 = 0.15;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // Run many frames spawning a steady trickle. With recycling, the free-list
    // count must stay bounded by capacity across ALL frames and the alive list
    // must never contain a duplicate or OOB slot (Bugs A/C/D under churn).
    let mut elapsed = 0.0f32;
    for frame in 1..=30u32 {
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, 3, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        assert!(
            fr.free_count <= CAPACITY,
            "frame {frame}: free_count {} must never exceed capacity (Bug A)",
            fr.free_count
        );
        assert!(
            fr.instance_count <= CAPACITY,
            "frame {frame}: instance_count {} must never exceed capacity (no \
             duplicate slots counted alive — Bugs A/D)",
            fr.instance_count
        );
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "frame {frame}: free + alive must equal capacity every frame"
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    // --- Bug C: over-pop. Ask to spawn FAR more than the free count (and more
    // than capacity) in a single frame. The pop must be underflow-safe: no OOB
    // read, no spawn into a live slot, counts stay bounded. ---
    let before = read_frame(gpu, &buffers);
    let overpop = 1000u32; // >> CAPACITY and >> free slots
    elapsed += DT;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, overpop, DT, LIFETIME, elapsed),
    );
    let after = read_frame(gpu, &buffers);
    assert!(
        after.instance_count <= CAPACITY,
        "over-pop: instance_count {} must stay <= capacity {CAPACITY} (Bug C: \
         excess pops fail safely instead of wrapping/corrupting)",
        after.instance_count
    );
    assert!(
        after.free_count <= CAPACITY,
        "over-pop: free_count {} must stay <= capacity (no underflow wrap)",
        after.free_count
    );
    assert_eq!(
        after.free_count + after.instance_count,
        CAPACITY,
        "over-pop: free + alive must STILL equal capacity (no slots lost or \
         double-counted)"
    );
    // The crucial memory-safety assertion: every live slot is a real, distinct,
    // in-range slot. A wrapped pop (~u32::MAX) reading dead_indices[prev] and
    // spawning into garbage would surface here as an OOB / duplicate slot.
    assert_alive_list_consistent(&after, CAPACITY);
    let _ = before;

    // --- The buffers are not corrupted: keep simulating and the invariant holds. ---
    for frame in 1..=5u32 {
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, 2, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "post-over-pop frame {frame}: free + alive must equal capacity \
             (buffers remained consistent after the over-pop)"
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    eprintln!(
        "gpu_particles_recycle_and_overpop_on_gpu: ran on {:?}; over-pop \
         requested {overpop}, alive after = {} (capped at capacity {CAPACITY})",
        gpu.adapter_info().backend,
        after.instance_count,
    );
}

// ---------------------------------------------------------------------------
// 4. Velocity-inheritance parity (Bug 1: G2 + G3)
// ---------------------------------------------------------------------------
//
// The CPU semantics (modifier.rs / spawn.rs):
//   * No InheritVelocity modifier  -> particle inherits ZERO emitter velocity.
//   * InheritMode::Initial         -> emitter_velocity * factor added ONCE at
//                                     spawn (spawn.rs `initial_inherited_velocity`),
//                                     and NOT per-frame (`Modifier::apply` no-op).
//   * InheritMode::Current         -> emitter_velocity * factor added EACH frame
//                                     in sim (`Modifier::apply`), and NOT at spawn.
//
// The GPU spawn kernel's per-thread direction/speed are a deterministic function
// of `spawn_base_seed` + thread index, so running the SAME seed twice — once with
// emitter_velocity = 0, once with emitter_velocity = V — keeps the `dir*speed`
// base identical and lets the velocity DELTA isolate the inherited term exactly.
// That delta is what we compare against the CPU rule `V * factor`.

/// One inheritance scenario's spawned-particle velocities, read back after a
/// single production frame (spawn -> sim -> compact) on `variant`.
///
/// `spawn_n` particles are emitted into a fresh `CAP`-slot buffer set with the
/// given `emitter_velocity`, `inherit_initial_factor`, and
/// `inherit_current_factor`; the velocities of the live particles are returned in
/// slot order (the seeded free list pops slots `CAP-1, CAP-2, ...`, so a given
/// thread index maps to a fixed slot run-to-run — the per-run ordering is stable).
fn spawn_velocities(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    variant: &ParticleVariantKey,
    emitter_velocity: [f32; 3],
    inherit_initial_factor: f32,
    inherit_current_factor: f32,
    spawn_n: u32,
    dt: f32,
) -> Vec<[f32; 3]> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 64;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        delta_time: dt,
        elapsed: dt,
        // Long lifetime so nothing dies; a fixed speed so dir*speed is stable.
        speed_lifetime_range: [2.0, 2.0, 1_000.0, 1_000.0],
        spawn_base_seed: 0xABCD_1234,
        emitter_velocity,
        inherit_initial_factor,
        inherit_current_factor,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "inherit_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(variant)
        .expect("requested sim variant must be built before spawn_velocities");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("inherit_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    let particles = readback_particles(gpu, &buffers.buffer_b, CAP as usize);
    particles
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| p.velocity)
        .collect()
}

#[test]
fn gpu_velocity_inheritance_matches_cpu_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    // Build the variants we need: base (no per-frame inherit) and the
    // Current-mode variant (MOD_INHERIT_VELOCITY).
    let mut pipelines = VfxGpuPipelines::new(gpu);
    let base = ParticleVariantKey::default();
    let current_variant =
        ParticleVariantKey::from_modifiers(&[acacia_vfx::effect::ModifierDesc::InheritVelocity {
            factor: 0.5,
            mode: acacia_vfx::effect::InheritModeDesc::Current,
        }]);
    pipelines.ensure_sim_variant(device, &current_variant);

    let emitter_vel = [3.0_f32, -4.0, 12.0];
    let dt = 0.25_f32;
    let spawn_n = 8u32;
    let eps = 1e-4_f32;

    // --- (a) No inherit modifier: velocity is independent of emitter velocity ---
    // Run the same seed with emitter_velocity = 0 and = V on the BASE variant
    // (no Current block) and with inherit_initial_factor = 0. The two runs must
    // produce IDENTICAL spawn velocities: the GPU added zero emitter velocity,
    // exactly like the CPU with no InheritVelocity modifier.
    let no_inherit_zero = spawn_velocities(gpu, &pipelines, &base, [0.0; 3], 0.0, 0.0, spawn_n, dt);
    let no_inherit_v = spawn_velocities(gpu, &pipelines, &base, emitter_vel, 0.0, 0.0, spawn_n, dt);
    assert_eq!(no_inherit_zero.len(), spawn_n as usize);
    assert_eq!(no_inherit_v.len(), spawn_n as usize);
    for (z, v) in no_inherit_zero.iter().zip(no_inherit_v.iter()) {
        for axis in 0..3 {
            assert!(
                (z[axis] - v[axis]).abs() < eps,
                "no-inherit emitter must not change spawn velocity (CPU parity): \
                 axis {axis} {z:?} vs {v:?}"
            );
        }
    }

    // --- (b) Initial mode: emitter_velocity * factor added ONCE at spawn ---
    // Base variant (Initial adds NO per-frame block) with inherit_initial_factor.
    // Delta vs the zero-emitter baseline must equal exactly emitter_vel * factor
    // (the CPU `spawn::initial_inherited_velocity` result), and it must NOT be
    // applied a second time per frame.
    let init_factor = 0.5_f32;
    let initial_v = spawn_velocities(
        gpu,
        &pipelines,
        &base,
        emitter_vel,
        init_factor,
        0.0,
        spawn_n,
        dt,
    );
    assert_eq!(initial_v.len(), spawn_n as usize);
    for (base_vel, with_init) in no_inherit_zero.iter().zip(initial_v.iter()) {
        for axis in 0..3 {
            let expected = base_vel[axis] + emitter_vel[axis] * init_factor;
            assert!(
                (with_init[axis] - expected).abs() < eps,
                "Initial inherit must add emitter_vel*{init_factor} ONCE at spawn: \
                 axis {axis} got {}, expected {expected} (base {} + {})",
                with_init[axis],
                base_vel[axis],
                emitter_vel[axis] * init_factor
            );
        }
    }

    // --- (c) Current mode: emitter_velocity * factor added EACH frame in sim,
    //         and NOT at spawn ---
    // Use the MOD_INHERIT_VELOCITY variant with inherit_current_factor and
    // inherit_initial_factor = 0 (so spawn adds nothing). After ONE sim step the
    // velocity delta vs the zero-emitter baseline must equal exactly
    // emitter_vel * factor (one application), confirming Current is a sim-time —
    // not a spawn-time — contribution and is applied once per frame.
    let cur_factor = 0.5_f32;
    let current_v = spawn_velocities(
        gpu,
        &pipelines,
        &current_variant,
        emitter_vel,
        0.0,
        cur_factor,
        spawn_n,
        dt,
    );
    assert_eq!(current_v.len(), spawn_n as usize);
    for (base_vel, with_cur) in no_inherit_zero.iter().zip(current_v.iter()) {
        for axis in 0..3 {
            // One sim step applied the Current inherit exactly once.
            let expected = base_vel[axis] + emitter_vel[axis] * cur_factor;
            assert!(
                (with_cur[axis] - expected).abs() < eps,
                "Current inherit must add emitter_vel*{cur_factor} once PER FRAME \
                 in sim (not at spawn): axis {axis} got {}, expected {expected}",
                with_cur[axis]
            );
        }
    }

    // --- (d) Current is per-FRAME: a second sim step adds it again. ---
    // Re-running the same scenario with dt over two frames would double the
    // contribution. We verify the per-frame nature directly: drive two sim steps
    // on one buffer set and confirm the delta doubles.
    {
        let queue = gpu.queue();
        const CAP: u32 = 64;
        let mut pool = BufferPool::default();
        let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);
        let sim_pipeline = pipelines.sim_pipeline(&current_variant).unwrap();

        // Frame 1: spawn spawn_n with current factor, no initial.
        let mut p = SimParams {
            capacity: CAP,
            spawn_count: spawn_n,
            delta_time: dt,
            elapsed: dt,
            speed_lifetime_range: [2.0, 2.0, 1_000.0, 1_000.0],
            spawn_base_seed: 0xABCD_1234,
            emitter_velocity: emitter_vel,
            inherit_current_factor: cur_factor,
            ..Default::default()
        };
        let mesh = dummy_mesh_buffer(device);
        let luts = dummy_luts_buffer(device);
        let run = |params: &SimParams| {
            let params_buf = create_buffer(
                device,
                "inherit_2f_params",
                bytemuck::bytes_of(params),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("inherit_2f_encoder"),
            });
            pipelines.record_emitter_frame(
                device,
                &mut encoder,
                &buffers,
                &params_buf,
                &mesh,
                &luts,
                sim_pipeline,
                params.spawn_count,
                params.capacity,
            );
            gpu.submit(encoder.finish());
        };
        run(&p);
        // Frame 2: spawn 0 (so no new particles), step sim again -> Current
        // inherit applies a SECOND time to the surviving particles.
        p.spawn_count = 0;
        p.elapsed = 2.0 * dt;
        run(&p);

        let two_frame: Vec<[f32; 3]> = readback_particles(gpu, &buffers.buffer_b, CAP as usize)
            .iter()
            .filter(|q| q.flags & PARTICLE_ALIVE != 0)
            .map(|q| q.velocity)
            .collect();
        assert_eq!(two_frame.len(), spawn_n as usize);
        for (base_vel, with_two) in no_inherit_zero.iter().zip(two_frame.iter()) {
            for axis in 0..3 {
                // Two sim steps => Current applied twice.
                let expected = base_vel[axis] + 2.0 * emitter_vel[axis] * cur_factor;
                assert!(
                    (with_two[axis] - expected).abs() < eps,
                    "Current inherit over two frames must add emitter_vel*{cur_factor} \
                     TWICE: axis {axis} got {}, expected {expected}",
                    with_two[axis]
                );
            }
        }
    }

    eprintln!(
        "gpu_velocity_inheritance_matches_cpu_on_gpu: ran on {:?}; no-inherit \
         delta=0, Initial+Current each add emitter_vel*0.5 (Current per-frame)",
        gpu.adapter_info().backend,
    );
}

// ---------------------------------------------------------------------------
// 5. Per-frame spawn-seed decorrelation (Bug 2: S2)
// ---------------------------------------------------------------------------
//
// The GPU spawn seed previously derived only from the emitter's CONSTANT seed,
// so thread i drew the same velocity/lifetime/direction every frame (banding).
// `SimParams::from_effect` now folds the per-step microsecond stream offset
// (`elapsed_to_stream(elapsed_prev)`) into the seed, mirroring the CPU re-seed,
// so consecutive frames decorrelate while a fixed seed + elapsed sequence still
// replays bit-for-bit.

/// Spawn `n` particles into a FRESH buffer set with params built by
/// `SimParams::from_effect` for the given timeline, and read back the live
/// particles' `(velocity, lifetime)` in slot order. A fresh buffer set per call
/// isolates each "frame" so the readback reflects only that frame's spawn.
fn from_effect_spawn_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    effect: &acacia_vfx::effect::ParticleEffect,
    seed: u64,
    elapsed: f32,
    elapsed_prev: f32,
    spawn_n: u32,
    dt: f32,
) -> Vec<([f32; 3], f32)> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 64;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    // This is the exact production seed path (Bug 2 lives in from_effect).
    let params = SimParams::from_effect(
        effect,
        CAP,
        spawn_n,
        dt,
        elapsed,
        elapsed_prev,
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        seed,
    );
    let params_buf = create_buffer(
        device,
        "seed_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("seed_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.velocity, p.lifetime))
        .collect()
}

#[test]
fn gpu_spawn_rng_decorrelates_across_frames_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };

    let pipelines = VfxGpuPipelines::new(gpu);
    // Distinct speed + lifetime ranges so both the velocity and lifetime draws
    // are observable; direction is hashed regardless.
    let effect = acacia_vfx::effect::ParticleEffect {
        speed_range: (1.0, 5.0),
        lifetime_range: (2.0, 9.0),
        ..Default::default()
    };
    let seed = 0x1357_9BDFu64;
    let dt = 0.016_f32;
    let spawn_n = 8u32;

    // Frame 0: elapsed_prev = 0.0 (this step ran 0 -> dt).
    let frame0 = from_effect_spawn_readback(gpu, &pipelines, &effect, seed, dt, 0.0, spawn_n, dt);
    // Frame 1: elapsed_prev = dt (next step ran dt -> 2*dt).
    let frame1 =
        from_effect_spawn_readback(gpu, &pipelines, &effect, seed, 2.0 * dt, dt, spawn_n, dt);
    assert_eq!(frame0.len(), spawn_n as usize);
    assert_eq!(frame1.len(), spawn_n as usize);

    // The two consecutive frames must NOT be identical (the banding bug): at
    // least one particle's velocity OR lifetime differs. (Without the seed fold
    // every thread reproduced the prior frame exactly.)
    let any_diff = frame0.iter().zip(frame1.iter()).any(|(a, b)| {
        let (va, la) = a;
        let (vb, lb) = b;
        va != vb || (la - lb).abs() > 1e-6
    });
    assert!(
        any_diff,
        "consecutive GPU frames drew identical spawn randomness (banding): \
         {frame0:?} vs {frame1:?}"
    );

    // Determinism: replaying frame 0 (same seed + same elapsed sequence) must
    // reproduce the identical spawn state bit-for-bit.
    let frame0_replay =
        from_effect_spawn_readback(gpu, &pipelines, &effect, seed, dt, 0.0, spawn_n, dt);
    assert_eq!(
        frame0, frame0_replay,
        "a fixed seed + identical elapsed must replay spawns bit-for-bit"
    );

    eprintln!(
        "gpu_spawn_rng_decorrelates_across_frames_on_gpu: ran on {:?}; \
         consecutive frames differ, fixed seed replays identically",
        gpu.adapter_info().backend,
    );
}

// ---------------------------------------------------------------------------
// 6. Spawn-time emitter SHAPE sampling parity (analytic shapes)
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel (`particle_spawn.wgsl`) ports the analytic CPU emitter
// shapes (`shape.rs::EmitterShape3D::sample`): Point, Sphere, Hemisphere, Cone,
// Box. The GPU drives randomness from a per-thread *hashed* seed (distinct salts
// per draw) whereas the CPU walks a sequential PCG32 `Rng`, so a given thread's
// values do NOT match the CPU particle-for-particle. What MUST match is the
// distribution: every spawned particle obeys the SAME bounds/invariants the CPU
// `shape.rs` proptests assert (sphere `pos.length() <= radius`, cone
// `dir·+Y >= cos(half_angle)` + base-disk radius bound, box within half-extents).
// These tests assert those bounds over many spawned particles on a real device —
// statistical parity, not bit-equality. MeshSurface stays the Point fallback
// (origin) until mesh upload lands (a separate follow-up task).

/// The +Y axis the directional shapes (Hemisphere, Cone) open along; matches
/// `shape.rs`'s `UP_3D`.
const SHAPE_UP: [f32; 3] = [0.0, 1.0, 0.0];

/// Spawn `spawn_n` particles for an emitter `shape` (kind + packed params) into a
/// fresh buffer set, run ONE production frame (spawn -> sim -> compact) with
/// `dt == 0` so the read-back position equals the spawn position exactly (no
/// `vel*dt` integration drift), and return the live particles' `(position,
/// velocity)`. `emitter_position` is the origin so the local shape position is
/// the world position; `speed` is fixed so `velocity == dir * speed` and the
/// direction can be recovered by `velocity / speed`.
fn spawn_shape_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    shape_kind: ShapeKind,
    shape_params: [f32; 4],
    speed: f32,
    spawn_n: u32,
) -> Vec<([f32; 3], [f32; 3])> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 4096;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        // dt == 0: the sim pass ages by 0 and integrates `position += vel*0`, so
        // the read-back position is exactly the spawn position (the shape sample).
        delta_time: 0.0,
        elapsed: 0.0,
        // Fixed speed in x/y; long lifetime in z/w so nothing dies before readback.
        speed_lifetime_range: [speed, speed, 1_000.0, 1_000.0],
        spawn_base_seed: 0x5EED_1234,
        shape_kind: shape_kind as u32,
        shape_params,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "shape_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    // Analytic shapes never read the mesh buffer (mesh_triangle_count == 0); bind
    // the dummy so the layout is satisfied.
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("shape_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.position, p.velocity))
        .collect()
}

/// Spawn `spawn_n` particles for a `MeshSurface` emitter whose surface sampling
/// data is `mesh_data`, run ONE production frame (`dt == 0` so the read-back
/// position is exactly the spawn sample), and return the live particles'
/// `(position, velocity)`. The mesh triangle buffer is built + cached through the
/// production [`GpuParticleState::mesh_buffer`] path (so the cache + packing are
/// exercised end to end), and `SimParams::mesh_triangle_count` is set from it.
fn spawn_mesh_surface_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    state: &mut acacia_vfx::GpuParticleState,
    mesh_id: acacia_core::AssetId,
    mesh_data: &MeshSampleData,
    speed: f32,
    spawn_n: u32,
) -> Vec<([f32; 3], [f32; 3])> {
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 4096;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    // Build (or reuse) the cached GPU triangle buffer for this mesh id.
    let mesh = state.mesh_buffer(device, mesh_id, mesh_data);
    // No over-lifetime modifier here: bind a zeroed LUT (never sampled).
    let luts = dummy_luts_buffer(device);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        delta_time: 0.0,
        elapsed: 0.0,
        speed_lifetime_range: [speed, speed, 1_000.0, 1_000.0],
        spawn_base_seed: 0x5EED_1234,
        shape_kind: ShapeKind::MeshSurface as u32,
        mesh_triangle_count: mesh.triangle_count,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "mesh_shape_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mesh_shape_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh.buffer,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.position, p.velocity))
        .collect()
}

/// Vector length of a `[f32; 3]`.
fn len3(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Dot product of two `[f32; 3]`.
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn gpu_spawn_sphere_shape_within_radius_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let radius = 3.5_f32;
    let speed = 2.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Sphere,
        [radius, 0.0, 0.0, 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `sphere_positions_within_radius` proptest: every
    // position lies inside the sphere (volume-uniform spawn).
    let mut max_r = 0.0_f32;
    let mut min_r = f32::MAX;
    for (pos, vel) in &out {
        let r = len3(*pos);
        prop_le(r, radius + 1e-3, "sphere position within radius");
        max_r = max_r.max(r);
        min_r = min_r.min(r);
        // Velocity = outward unit direction * speed.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "sphere |velocity| == speed");
    }
    // Sanity that the distribution actually fills the volume (not all clustered at
    // the origin): the farthest sample reaches well past the mid-radius, and the
    // nearest is well inside — i.e. the cbrt radius scaling spread the points.
    assert!(
        max_r > radius * 0.7,
        "sphere spawn should reach near the surface; max_r = {max_r}, radius = {radius}"
    );
    assert!(
        min_r < radius * 0.5,
        "sphere spawn should populate the interior; min_r = {min_r}"
    );

    eprintln!(
        "gpu_spawn_sphere_shape_within_radius_on_gpu: ran on {:?}; {} particles, \
         radius bound {radius}, observed r in [{min_r:.3}, {max_r:.3}]",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_cone_shape_within_angle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let angle = std::f32::consts::FRAC_PI_6; // 30 degrees half-angle
    let radius = 0.75_f32;
    let speed = 4.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Cone,
        [angle, radius, 0.0, 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    let cos_angle = angle.cos();
    let mut max_disk_r = 0.0_f32;
    let mut max_dot = -1.0_f32;
    for (pos, vel) in &out {
        // Position is on the base disk (y == 0) within the disk radius — the CPU
        // cone samples the XZ base disk only.
        prop_close(
            pos[1],
            0.0,
            1e-3,
            "cone position on the base plane (y == 0)",
        );
        let disk_r = (pos[0] * pos[0] + pos[2] * pos[2]).sqrt();
        prop_le(
            disk_r,
            radius + 1e-3,
            "cone position within base-disk radius",
        );
        max_disk_r = max_disk_r.max(disk_r);

        // Direction stays within the half-angle of +Y: same invariant as the CPU
        // `cone_directions_within_angle` proptest (dir·+Y >= cos(half_angle)).
        let speed_len = len3(*vel);
        prop_close(speed_len, speed, 1e-3, "cone |velocity| == speed");
        let dir = [vel[0] / speed_len, vel[1] / speed_len, vel[2] / speed_len];
        let d = dot3(dir, SHAPE_UP);
        prop_ge(
            d,
            cos_angle - 1e-3,
            "cone direction within the half-angle of +Y",
        );
        max_dot = max_dot.max(d);
    }
    assert!(
        max_disk_r > radius * 0.6,
        "cone base disk should be populated near its rim; max_disk_r = {max_disk_r}"
    );

    eprintln!(
        "gpu_spawn_cone_shape_within_angle_on_gpu: ran on {:?}; {} particles, \
         half-angle {angle:.3} (cos {cos_angle:.3}), max dir·+Y = {max_dot:.4}, \
         max disk r = {max_disk_r:.3} (radius {radius})",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_box_shape_within_extents_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let he = [1.0_f32, 2.0, 3.0];
    let speed = 5.0_f32;
    let spawn_n = 2048u32;
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::Box,
        [he[0], he[1], he[2], 0.0],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `box_face_normals_are_unit_axis` test: positions are
    // within the half-extents and the direction is a unit axis (face normal).
    let mut max_abs = [0.0_f32; 3];
    for (pos, vel) in &out {
        for axis in 0..3 {
            prop_le(
                pos[axis].abs(),
                he[axis] + 1e-3,
                "box position within half-extents",
            );
            max_abs[axis] = max_abs[axis].max(pos[axis].abs());
        }
        // Velocity = a unit face normal * speed: |velocity| == speed and the
        // normalized direction has exactly one non-zero (±1) component.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "box |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        let nonzero = (0..3).filter(|&a| dir[a].abs() > 1e-3).count();
        assert_eq!(
            nonzero, 1,
            "box direction must be an axis-aligned face normal, got {dir:?}"
        );
    }
    for axis in 0..3 {
        assert!(
            max_abs[axis] > he[axis] * 0.6,
            "box spawn should fill axis {axis} toward its extent; max_abs = {} he = {}",
            max_abs[axis],
            he[axis]
        );
    }

    eprintln!(
        "gpu_spawn_box_shape_within_extents_on_gpu: ran on {:?}; {} particles, \
         half-extents {he:?}, observed max |pos| {max_abs:?}",
        gpu.adapter_info().backend,
        out.len(),
    );
}

// ---------------------------------------------------------------------------
// 7. Spawn-time MeshSurface shape sampling parity (mesh upload + GPU sampling)
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel's MeshSurface case (`particle_spawn.wgsl`) ports the CPU
// `MeshSampleData::sample` (shape.rs): pick a triangle by an area-weighted binary
// search over the cumulative-area prefix sums, sample uniform barycentric
// coordinates (the CPU reflection method), interpolate the position, and use the
// normalized interpolated vertex normal as the direction. The triangle data is
// uploaded once per mesh through the production `GpuParticleState::mesh_buffer`
// cache. As with the analytic shapes, the GPU drives randomness from a per-thread
// HASHED seed (not the CPU's sequential `Rng`), so this asserts the SAME bounds
// the CPU `mesh_surface_samples_on_quad` test asserts (every spawn lies ON the
// mesh surface with the face normal) — statistical/bounds parity, NOT per-particle
// equality.

/// A single triangle in the XZ plane with authored +Y normals: verts
/// (0,0,0)-(2,0,0)-(0,0,2). A particle spawned on it must satisfy y == 0,
/// x >= 0, z >= 0, x + z <= 2 (inside the triangle), direction == +Y.
fn single_triangle_mesh() -> acacia_mesh::Mesh {
    acacia_mesh::Mesh {
        positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        normals: vec![[0.0, 1.0, 0.0]; 3],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: acacia_mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 0.0, 2.0],
        },
        vertex_format: acacia_mesh::VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

/// A unit quad in the XZ plane (two triangles), normal +Y. verts
/// (0,0,0)-(1,0,0)-(1,0,1)-(0,0,1), indices [0,1,2, 0,2,3]. Identical to the CPU
/// `shape.rs::quad_mesh` used by `mesh_surface_samples_on_quad`.
fn unit_quad_mesh() -> acacia_mesh::Mesh {
    acacia_mesh::Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        bounds: acacia_mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.0, 1.0],
        },
        vertex_format: acacia_mesh::VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

#[test]
fn gpu_spawn_mesh_surface_single_triangle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);
    let mut state = acacia_vfx::GpuParticleState::default();

    let mesh = single_triangle_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("one positive-area triangle");
    let mesh_id = acacia_core::AssetId::new();

    let speed = 3.0_f32;
    let spawn_n = 2048u32;
    let out =
        spawn_mesh_surface_readback(gpu, &pipelines, &mut state, mesh_id, &data, speed, spawn_n);
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");
    // The mesh buffer was uploaded + cached once.
    assert_eq!(state.mesh_cache_len(), 1);
    assert!(state.has_mesh(mesh_id));

    // Every spawned position lies ON the triangle: in-plane (y == 0) and inside
    // the triangle's barycentric region (x >= 0, z >= 0, x + z <= 2). The
    // direction is exactly the face normal +Y.
    let mut max_x = 0.0_f32;
    let mut max_z = 0.0_f32;
    for (pos, vel) in &out {
        prop_close(pos[1], 0.0, 1e-3, "mesh-surface position in-plane (y == 0)");
        prop_ge(
            pos[0],
            -1e-3,
            "mesh-surface position x >= 0 (triangle bound)",
        );
        prop_ge(
            pos[2],
            -1e-3,
            "mesh-surface position z >= 0 (triangle bound)",
        );
        prop_le(
            pos[0] + pos[2],
            2.0 + 1e-3,
            "mesh-surface position within the triangle (x + z <= 2)",
        );
        max_x = max_x.max(pos[0]);
        max_z = max_z.max(pos[2]);

        // Direction == +Y face normal; |velocity| == speed.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "mesh-surface |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        prop_close(
            dir[0],
            0.0,
            1e-3,
            "mesh-surface dir.x == 0 (face normal +Y)",
        );
        prop_close(
            dir[1],
            1.0,
            1e-3,
            "mesh-surface dir.y == 1 (face normal +Y)",
        );
        prop_close(
            dir[2],
            0.0,
            1e-3,
            "mesh-surface dir.z == 0 (face normal +Y)",
        );
    }
    // The sampling should actually populate the triangle interior, not cluster at
    // one vertex.
    assert!(
        max_x > 0.8,
        "mesh spawn should spread across x; max_x = {max_x}"
    );
    assert!(
        max_z > 0.8,
        "mesh spawn should spread across z; max_z = {max_z}"
    );

    eprintln!(
        "gpu_spawn_mesh_surface_single_triangle_on_gpu: ran on {:?}; {} particles \
         on the triangle, dir == +Y, max (x,z) = ({max_x:.3}, {max_z:.3})",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_mesh_surface_quad_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);
    let mut state = acacia_vfx::GpuParticleState::default();

    let mesh = unit_quad_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
    let mesh_id = acacia_core::AssetId::new();

    let speed = 2.0_f32;
    let spawn_n = 4000u32;
    let out =
        spawn_mesh_surface_readback(gpu, &pipelines, &mut state, mesh_id, &data, speed, spawn_n);
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `mesh_surface_samples_on_quad`: every position is on
    // the quad (y == 0, x and z within [0, 1]) and the direction is +Y.
    let mut count_tri_a = 0usize; // x + z <= 1 (the [0,1,2] triangle)
    let mut count_tri_b = 0usize; // x + z >= 1 (the [0,2,3] triangle)
    let mut sum_xz = [0.0_f64; 2];
    for (pos, vel) in &out {
        prop_close(pos[1], 0.0, 1e-3, "quad position in-plane (y == 0)");
        prop_ge(pos[0], -1e-3, "quad position x >= 0");
        prop_le(pos[0], 1.0 + 1e-3, "quad position x <= 1");
        prop_ge(pos[2], -1e-3, "quad position z >= 0");
        prop_le(pos[2], 1.0 + 1e-3, "quad position z <= 1");
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "quad |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        prop_close(dir[1], 1.0, 1e-3, "quad direction is +Y face normal");

        if pos[0] + pos[2] <= 1.0 {
            count_tri_a += 1;
        } else {
            count_tri_b += 1;
        }
        sum_xz[0] += pos[0] as f64;
        sum_xz[1] += pos[2] as f64;
    }

    // Both equal-area triangles must be populated (area-weighted selection picks
    // each ~50% of the time). A loose split bound (each in 35%..65%) confirms the
    // cumulative-area binary search spreads spawns across both triangles rather
    // than collapsing onto one.
    let total = out.len() as f64;
    let frac_a = count_tri_a as f64 / total;
    assert!(
        (0.35..=0.65).contains(&frac_a),
        "area-weighted selection must hit both quad triangles ~evenly; \
         tri A fraction = {frac_a:.3} (A={count_tri_a}, B={count_tri_b})"
    );
    // Mean position should sit near the quad center (0.5, 0.5) for a uniform fill.
    let mean = [sum_xz[0] / total, sum_xz[1] / total];
    assert!(
        (mean[0] - 0.5).abs() < 0.08 && (mean[1] - 0.5).abs() < 0.08,
        "uniform surface fill should center near (0.5, 0.5); got {mean:?}"
    );

    let n = out.len();
    let (mx, mz) = (mean[0], mean[1]);
    eprintln!(
        "gpu_spawn_mesh_surface_quad_on_gpu: ran on {:?}; {n} particles on the quad, \
         tri split A/B = {count_tri_a}/{count_tri_b}, mean (x,z) = ({mx:.3}, {mz:.3})",
        gpu.adapter_info().backend,
    );
}

#[test]
fn gpu_spawn_mesh_surface_no_data_falls_back_to_point_on_gpu() {
    // A MeshSurface emitter with mesh_triangle_count == 0 (mesh not resolved yet)
    // must fall back to the Point behavior: spawn at the origin with a random
    // unit-direction — exactly the CPU `MeshSurface`-without-data path.
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let speed = 2.0_f32;
    let spawn_n = 512u32;
    // shape_kind = MeshSurface but no triangles bound -> Point fallback. Reuse the
    // analytic helper (it binds the dummy mesh + sets mesh_triangle_count = 0).
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::MeshSurface,
        [0.0; 4],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize);
    for (pos, vel) in &out {
        prop_close(
            len3(*pos),
            0.0,
            1e-3,
            "no-data mesh-surface spawns at origin",
        );
        prop_close(
            len3(*vel),
            speed,
            1e-3,
            "no-data mesh-surface |velocity| == speed",
        );
    }

    eprintln!(
        "gpu_spawn_mesh_surface_no_data_falls_back_to_point_on_gpu: ran on {:?}; \
         {} particles at the origin (Point fallback)",
        gpu.adapter_info().backend,
        out.len(),
    );
}

// ---------------------------------------------------------------------------
// 8. Spawn-time start color / size / rotation authoring
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel (`particle_spawn.wgsl`) used to hardcode every spawned
// particle to `color = vec4(1,1,1,1)`, `size = 1.0`, `rotation = 0.0`, so GPU
// particles always rendered solid white. It now AUTHORS those from
// `SimParams.start_color / start_size / start_rotation` (which `from_effect`
// defaults to the CPU spawn defaults — opaque white / 1.0 / 0.0). This test
// drives the kernel with a NON-white start color, a NON-unit start size, and a
// non-zero start rotation set directly on `SimParams`, then reads the spawned
// particles back and asserts each carries those exact values. `dt == 0` and the
// BASE sim variant (no over-lifetime modifiers) mean the sim pass leaves the
// spawned color/size/rotation untouched, so the readback is the spawn value.

#[test]
fn gpu_spawn_authors_start_color_size_rotation_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAP: u32 = 64;
    let spawn_n = 12u32;
    // A distinct, non-white start color, non-unit size, non-zero rotation.
    let start_color = [0.25_f32, 0.5, 0.75, 0.5];
    let start_size = 3.5_f32;
    let start_rotation = 1.25_f32;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        // dt == 0: the base sim ages by 0 and integrates pos += vel*0, so the
        // spawned color/size/rotation are read back unchanged.
        delta_time: 0.0,
        elapsed: 0.0,
        speed_lifetime_range: [1.0, 1.0, 1_000.0, 1_000.0],
        spawn_base_seed: 0x57A2_7C01,
        start_color,
        start_size,
        start_rotation,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "start_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("start_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    let live: Vec<ParticleGpu> = readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .into_iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .collect();
    assert_eq!(
        live.len(),
        spawn_n as usize,
        "every spawn slot must be live"
    );

    let eps = 1e-6_f32;
    for p in &live {
        for c in 0..4 {
            assert!(
                (p.color[c] - start_color[c]).abs() < eps,
                "spawn must author start_color[{c}]: got {}, expected {}",
                p.color[c],
                start_color[c]
            );
        }
        assert!(
            (p.size - start_size).abs() < eps,
            "spawn must author start_size: got {}, expected {start_size}",
            p.size
        );
        assert!(
            (p.rotation - start_rotation).abs() < eps,
            "spawn must author start_rotation: got {}, expected {start_rotation}",
            p.rotation
        );
    }

    // And the production seam: `from_effect` defaults the start values to the CPU
    // spawn defaults (opaque white / 1.0 / 0.0) so a plain effect still spawns
    // white size-1 particles (no regression for the existing render path).
    let effect = acacia_vfx::effect::ParticleEffect::default();
    let p = SimParams::from_effect(
        &effect,
        CAP,
        0,
        0.016,
        0.0,
        0.0,
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        0,
    );
    assert_eq!(p.start_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(p.start_size, 1.0);
    assert_eq!(p.start_rotation, 0.0);

    eprintln!(
        "gpu_spawn_authors_start_color_size_rotation_on_gpu: ran on {:?}; {} particles \
         with color {start_color:?}, size {start_size}, rotation {start_rotation}",
        gpu.adapter_info().backend,
        live.len(),
    );
}

// ---------------------------------------------------------------------------
// 9. Over-lifetime modifiers via baked curve LUTs (size / color / velocity)
// ---------------------------------------------------------------------------
//
// The sim shader used to FAKE color/size over lifetime (a white->fade ramp and a
// grow-then-shrink stand-in) and did not do Force/Velocity over lifetime at all.
// It now samples a baked curve/gradient LUT uniform (`OverLifetimeLuts`) keyed on
// `life_t = age / lifetime`, matching the CPU `Curve`/`Gradient::sample`. Unlike
// the RNG-driven spawn shapes (statistical parity), these modifiers are
// DETERMINISTIC. Each test asserts two things: (1) the GPU value matches the
// 16-tap LUT reconstruction of the curve to floating-point precision (the shader
// bakes `sample` at the taps and `mix()`es — exactly `lut_reconstruct`), and
// (2) that LUT reconstruction tracks the true `Curve`/`Gradient::sample` within a
// documented fidelity bound (a 16-tap grid only deviates near curve corners that
// fall between taps).
//
// These tests seed particles directly at chosen ages (so each particle's `life_t`
// is known and the curve is probed across its whole range in ONE dispatch),
// upload the baked LUT, run ONE sim step of the modifier's variant with `dt == 0`
// (so `life_t == age` and velocity-over-lifetime is applied exactly once), then
// read back and compare against the CPU curve sampled at each particle's `life_t`.

/// Sixteen ages evenly spanning `[0, 1]` (the LUT taps) plus a few off-tap values
/// so interpolation between taps is exercised too. Used as per-particle `life_t`
/// (lifetime is fixed at 1.0).
fn over_lifetime_test_ages() -> Vec<f32> {
    let mut ages: Vec<f32> = (0..16).map(|i| i as f32 / 15.0).collect();
    // Off-tap values that fall between LUT taps (exercise the mix()).
    ages.extend_from_slice(&[0.05, 0.17, 0.33, 0.5, 0.66, 0.81, 0.97]);
    ages
}

/// Reconstruct `sample(t)` the way the sim shader samples the 16-tap LUT: take the
/// two CPU samples at the taps bracketing `t` and `mix()` between them. This is
/// the EXACT value the GPU should produce (the shader bakes `sample` at the taps,
/// then mixes), so the GPU readback must match this to floating-point precision.
/// `f` maps a normalized `t` to the sampled value (scalar or a vector component).
fn lut_reconstruct(t: f32, f: impl Fn(f32) -> f32) -> f32 {
    let last = (LUT_TAPS - 1) as f32;
    let x = t.clamp(0.0, 1.0) * last;
    let lo = x.floor();
    let hi = (lo + 1.0).min(last);
    let frac = x - lo;
    let a = f(lo / last);
    let b = f(hi / last);
    a + (b - a) * frac
}

/// Seed `ages.len()` live particles, slot `i` with `age = ages[i]`, lifetime 1.0
/// (so `life_t == age`), a known velocity, and white color / size 1 / rotation 0
/// as the pre-modifier baseline.
fn seed_aged_particles(ages: &[f32]) -> Vec<ParticleGpu> {
    ages.iter()
        .enumerate()
        .map(|(i, &age)| ParticleGpu {
            position: [0.0, 0.0, 0.0],
            age,
            velocity: [1.0, -2.0, 0.5],
            lifetime: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            size: 1.0,
            rotation: 0.0,
            seed: i as u32,
            flags: PARTICLE_ALIVE,
        })
        .collect()
}

/// Build the sim pipeline for `defines`, bind (params, particles, luts), run ONE
/// sim dispatch over `particles.len()` slots with `dt`, and read the particles
/// back. Isolates the sim shader's over-lifetime LUT math with controlled ages.
fn run_sim_lut(
    gpu: &GpuDevice,
    defines: &[&str],
    particles: &[ParticleGpu],
    luts: &OverLifetimeLuts,
    dt: f32,
) -> Vec<ParticleGpu> {
    let device = gpu.device();
    let capacity = particles.len() as u32;

    let particle_buf = create_buffer(
        device,
        "olt_particles",
        bytemuck::cast_slice(particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    let params = SimParams {
        capacity,
        delta_time: dt,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "olt_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let luts_buf = create_buffer(
        device,
        "olt_luts",
        bytemuck::bytes_of(luts),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Sim bind-group layout: uniform params + read_write particles + uniform LUTs
    // (the LUT is a uniform, so the pass stays within the 4-storage downlevel cap).
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("olt_sim_bgl"),
        entries: &[uniform_entry(0), storage_entry(1, false), uniform_entry(2)],
    });
    let module = shader_module(device, "vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, defines);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("olt_sim_pl"),
        bind_group_layouts: &[&layout],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("olt_sim"),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("olt_sim_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: luts_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("olt_sim_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("olt_sim_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(capacity.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    readback_particles(gpu, &particle_buf, capacity as usize)
}

#[test]
fn gpu_size_over_lifetime_matches_curve_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{Curve, CurveKey};

    let Some(gpu) = try_init_gpu() else { return };

    // A non-monotonic size curve (grow then shrink) so the LUT must track shape,
    // not just endpoints.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, 0.2_f32),
        CurveKey::new(0.35, 1.5),
        CurveKey::new(1.0, 0.4),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::SizeOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    // dt == 0 so life_t == seeded age exactly.
    let out = run_sim_lut(gpu, &[MOD_SIZE_OVER_LIFETIME], &particles, &luts, 0.0);

    // (1) The GPU value must MATCH the 16-tap LUT reconstruction of the curve to
    //     floating-point precision (the shader bakes `curve.sample` at the taps,
    //     then mixes — exactly what `lut_reconstruct` computes).
    // (2) That LUT reconstruction tracks the true `curve.sample` within a
    //     documented fidelity bound: a piecewise-linear curve re-sampled on a
    //     1/15 grid only deviates near key corners that fall between taps.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.06_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let lut_ref = lut_reconstruct(t, |s| curve.sample(s));
        assert!(
            (p.size - lut_ref).abs() <= recon_eps,
            "size at t={t}: GPU {} vs LUT reconstruction {lut_ref} (eps {recon_eps})",
            p.size
        );
        assert!(
            (lut_ref - curve.sample(t)).abs() <= fidelity_eps,
            "size LUT fidelity at t={t}: reconstruction {lut_ref} vs CPU {} (eps {fidelity_eps})",
            curve.sample(t)
        );
    }
    // Endpoints are exact LUT taps -> match the CPU sample very tightly.
    assert!((out[0].size - curve.sample(0.0)).abs() < 1e-5);
    assert!((out[15].size - curve.sample(1.0)).abs() < 1e-5);

    eprintln!(
        "gpu_size_over_lifetime_matches_curve_on_gpu: ran on {:?}; {} ages, size == \
         LUT reconstruction (<= {recon_eps}), reconstruction tracks curve (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_rotation_over_lifetime_is_absolute_set_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::gpu::variant::MOD_ROTATION_OVER_LIFETIME;
    use acacia_vfx::{Curve, CurveKey};

    let Some(gpu) = try_init_gpu() else { return };

    // Rotation curve 0 -> PI (radians). The CPU SETS rotation = curve(t)
    // (absolute), it does NOT integrate an angular velocity — the GPU stand-in
    // used to do `rotation += dt`, which this test would catch.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, 0.0_f32),
        CurveKey::new(1.0, std::f32::consts::PI),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::RotationOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let mut particles = seed_aged_particles(&ages);
    // Seed a NON-zero starting rotation: an absolute SET must overwrite it
    // (an integrate-style `rotation += ...` would carry this seed through).
    for p in &mut particles {
        p.rotation = 1.234;
    }
    // dt == 0: life_t == age. A linear curve with both keys on LUT taps (0 and 1)
    // reconstructs exactly, so the tolerance is tight.
    let out = run_sim_lut(gpu, &[MOD_ROTATION_OVER_LIFETIME], &particles, &luts, 0.0);

    let eps = 1e-4_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        // Linear 0->PI: curve.sample(t) == PI * t, reconstructed exactly on taps.
        let expected = curve.sample(t);
        assert!(
            (p.rotation - expected).abs() <= eps,
            "rotation-over-lifetime at t={t}: GPU {} vs CPU curve {expected} \
             (absolute set, not integrate)",
            p.rotation
        );
    }
    // The seeded 1.234 was overwritten (absolute set): t=0 -> 0, not 1.234.
    assert!(
        out[0].rotation.abs() < 1e-5,
        "t=0 rotation set to curve(0)=0"
    );

    eprintln!(
        "gpu_rotation_over_lifetime_is_absolute_set_on_gpu: ran on {:?}; {} ages, \
         rotation = curve(t) (absolute), seed overwritten",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_color_over_lifetime_matches_gradient_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{CurveKey, Gradient};
    use glam::Vec4;

    let Some(gpu) = try_init_gpu() else { return };

    // Red (opaque) -> green (mid) -> blue (transparent): every RGBA channel varies
    // over life, so a single-channel stand-in could not pass.
    let gradient = Gradient::from_keys(vec![
        CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
        CurveKey::new(0.5, Vec4::new(0.0, 1.0, 0.0, 0.5)),
        CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 0.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::ColorOverLifetime {
            gradient: gradient.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    let out = run_sim_lut(gpu, &[MOD_COLOR_OVER_LIFETIME], &particles, &luts, 0.0);

    // Per channel: GPU == LUT reconstruction (tight), and the reconstruction
    // tracks the true gradient within a documented fidelity bound. The mid key
    // (t=0.5) sits between LUT taps 7 (0.467) and 8 (0.533), so the green peak of
    // 1.0 reconstructs to ~0.933 there — the worst-case 16-tap error for this
    // gradient's slopes, which the bound covers.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.08_f32;
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let expected = gradient.sample(t);
        for c in 0..4 {
            let lut_ref = lut_reconstruct(t, |s| gradient.sample(s)[c]);
            assert!(
                (p.color[c] - lut_ref).abs() <= recon_eps,
                "color at t={t} ch{c}: GPU {} vs LUT reconstruction {lut_ref} (eps {recon_eps})",
                p.color[c]
            );
            assert!(
                (lut_ref - expected[c]).abs() <= fidelity_eps,
                "color LUT fidelity at t={t} ch{c}: reconstruction {lut_ref} vs CPU {} (eps {fidelity_eps})",
                expected[c]
            );
        }
    }
    // The fade is real: t=0 opaque, t=1 fully transparent (the old stand-in faded
    // white linearly and never produced this RGB ramp).
    assert!((out[0].color[3] - 1.0).abs() < 1e-5, "t=0 alpha opaque");
    assert!(out[15].color[3].abs() < 1e-5, "t=1 alpha transparent");
    assert!(
        out[0].color[0] > 0.9 && out[15].color[2] > 0.9,
        "red -> blue"
    );

    eprintln!(
        "gpu_color_over_lifetime_matches_gradient_on_gpu: ran on {:?}; {} ages, RGBA == \
         LUT reconstruction (<= {recon_eps}), reconstruction tracks gradient (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

#[test]
fn gpu_velocity_over_lifetime_matches_curve_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{Curve, CurveKey};
    use glam::Vec3;

    let Some(gpu) = try_init_gpu() else { return };

    // A Vec3 velocity-offset curve that varies per axis over life.
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, Vec3::new(0.0, 0.0, 0.0)),
        CurveKey::new(0.5, Vec3::new(4.0, -3.0, 1.0)),
        CurveKey::new(1.0, Vec3::new(0.0, 6.0, -2.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::VelocityOverLifetime {
            curve: curve.clone(),
        }],
        ..Default::default()
    };
    let luts = OverLifetimeLuts::from_effect(&effect);

    let ages = over_lifetime_test_ages();
    let particles = seed_aged_particles(&ages);
    // dt == 0: VelocityOverLifetime is `vel += curve(t)` (NOT scaled by dt), and
    // position does not integrate, so the read-back velocity is exactly
    // base_velocity + curve(life_t) applied once.
    let base_vel = particles[0].velocity; // same for every seeded particle
    let out = run_sim_lut(gpu, &[MOD_VELOCITY_OVER_LIFETIME], &particles, &luts, 0.0);

    // Per axis: GPU velocity == base + LUT-reconstructed curve offset (tight), and
    // the reconstruction tracks the true Vec3 curve within a fidelity bound. The
    // mid key (t=0.5) sits between LUT taps 7 (0.467) and 8 (0.533); the steepest
    // axis (y, peaking at -3 with a ~18/unit slope swing) reconstructs to ~-2.6
    // there — the worst-case 16-tap error for these magnitudes, which the bound
    // covers. The tight `recon_eps` is the load-bearing correctness check; this
    // looser bound just documents the LUT's approximation fidelity.
    let recon_eps = 1e-4_f32;
    let fidelity_eps = 0.5_f32;
    let axis = |off: glam::Vec3, a: usize| [off.x, off.y, off.z][a];
    for (i, p) in out.iter().enumerate() {
        let t = ages[i];
        let off = curve.sample(t);
        for a in 0..3 {
            let lut_off = lut_reconstruct(t, |s| axis(curve.sample(s), a));
            let expected = base_vel[a] + lut_off;
            assert!(
                (p.velocity[a] - expected).abs() <= recon_eps,
                "velocity at t={t} axis {a}: GPU {} vs base + LUT reconstruction {expected} \
                 (eps {recon_eps})",
                p.velocity[a]
            );
            assert!(
                (lut_off - axis(off, a)).abs() <= fidelity_eps,
                "velocity LUT fidelity at t={t} axis {a}: reconstruction {lut_off} vs CPU {} \
                 (eps {fidelity_eps})",
                axis(off, a)
            );
        }
    }
    // At t=0 the curve is zero, so velocity is unchanged from the seed.
    for a in 0..3 {
        assert!(
            (out[0].velocity[a] - base_vel[a]).abs() < 1e-5,
            "t=0 velocity offset is zero"
        );
    }

    eprintln!(
        "gpu_velocity_over_lifetime_matches_curve_on_gpu: ran on {:?}; {} ages, vel == \
         base + LUT reconstruction (<= {recon_eps}), reconstruction tracks curve (<= {fidelity_eps})",
        gpu.adapter_info().backend,
        ages.len(),
    );
}

// Small assertion helpers (kept local so the bounds read clearly above).
fn prop_le(value: f32, bound: f32, what: &str) {
    assert!(value <= bound, "{what}: {value} must be <= {bound}");
}
fn prop_ge(value: f32, bound: f32, what: &str) {
    assert!(value >= bound, "{what}: {value} must be >= {bound}");
}
fn prop_close(value: f32, target: f32, eps: f32, what: &str) {
    assert!(
        (value - target).abs() <= eps,
        "{what}: {value} must be within {eps} of {target}"
    );
}
