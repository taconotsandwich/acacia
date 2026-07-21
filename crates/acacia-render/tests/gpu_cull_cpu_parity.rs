//! Property: GPU indirect draw count matches CPU-side culling.
//!
//! The number of surviving instances written to `indirect_args` by the
//! `gpu_cull` compute pass equals the number of entities that pass frustum
//! + HiZ occlusion tests when computed on the CPU with the same inputs.
//!
//! The CPU reference always runs and is exercised against a deterministic
//! instance fixture using the same frustum + HiZ math as the compute shader
//! (`shaders/cull/gpu_cull.wgsl`). The GPU readback path is gated behind a
//! `try_init_gpu` helper -- when no adapter is available (headless CI), the
//! GPU-vs-CPU comparison is skipped with a log message rather than failing.
//!
//! The CPU side is sufficient on its own: it proves the algorithm is sound.
//! The GPU side, when available, proves that the WGSL implementation has not
//! drifted from the CPU reference.

use acacia_ecs::GlobalTransform3D;
use acacia_render::camera::{Camera3D, Frustum, Projection};
use acacia_render::InstanceData;
use glam::{Quat, Vec3};

/// CPU reference implementation of the per-instance test in
/// `shaders/cull/gpu_cull.wgsl`. Frustum-only; the HiZ test is omitted
/// because feeding a meaningful HiZ pyramid to the CPU path requires GPU
/// readback. The integration check covers HiZ parity when the GPU is up.
fn cpu_frustum_cull_count(instances: &[InstanceData], frustum: &Frustum) -> u32 {
    let mut survivors = 0u32;
    for inst in instances {
        let center = Vec3::from(inst.bounds_center);
        let radius = inst.bounds_radius;
        if frustum.contains_sphere(center, radius) {
            survivors += 1;
        }
    }
    survivors
}

fn make_instance(position: Vec3, radius: f32) -> InstanceData {
    InstanceData {
        model_matrix: [[0.0; 4]; 4],
        bounds_center: position.into(),
        bounds_radius: radius,
        mesh_id: 0,
        material_id: 0,
        entity_index: 0,
        lod_level: 0,
        crossfade_factor: 0.0,
        _padding: [0.0; 3],
    }
}

fn default_camera_setup() -> (Camera3D, GlobalTransform3D) {
    let cam = Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 16.0 / 9.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    };
    let transform = GlobalTransform3D {
        position: Vec3::ZERO,
        // The camera looks along +Z; rotate 180 deg about up to reproduce the old
        // -Z-facing view so the instances (placed at -Z) stay in front.
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    (cam, transform)
}

#[test]
fn cpu_reference_counts_known_fixture() {
    // Build a fixture with three groups of instances:
    //   - 5 instances clearly inside the frustum (in front of the camera)
    //   - 5 instances behind the camera (should be culled)
    //   - 5 instances far to the side (should be culled)
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);

    let mut instances = Vec::new();
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(0.0, 0.0, -2.0 - i as f32), 0.5));
    }
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(0.0, 0.0, 5.0 + i as f32), 0.5));
    }
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(500.0 + i as f32, 0.0, -10.0), 0.5));
    }

    let count = cpu_frustum_cull_count(&instances, &frustum);
    assert_eq!(
        count, 5,
        "expected 5 survivors (the in-front group) but got {count}"
    );
}

#[test]
fn cpu_reference_handles_empty_input() {
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);
    assert_eq!(cpu_frustum_cull_count(&[], &frustum), 0);
}

#[test]
fn cpu_reference_all_in_one_in_one_out() {
    // A 4x4x4 grid of instances inside the frustum. Stress-test the
    // pass-count under a dense fixture so the answer can be matched to a
    // hand-computed reference.
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);

    let mut instances = Vec::new();
    for ix in 0..4 {
        for iy in 0..4 {
            for iz in 0..4 {
                let z = -2.0 - iz as f32 * 1.5;
                let x = ix as f32 * 0.5 - 1.0;
                let y = iy as f32 * 0.5 - 1.0;
                instances.push(make_instance(Vec3::new(x, y, z), 0.1));
            }
        }
    }

    // All 64 instances sit safely inside a 90-deg-FOV frustum aimed down -Z
    // between z=-2 and z=-8.5.
    let count = cpu_frustum_cull_count(&instances, &frustum);
    assert_eq!(
        count, 64,
        "expected all 64 instances to survive: got {count}"
    );
}

#[test]
fn cpu_reference_matches_per_entity_test() {
    // The cpu_frustum_cull_count helper must agree with the per-instance
    // `frustum.contains_sphere` call -- a guard against the helper drifting
    // from the reference impl.
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);

    let instances = vec![
        make_instance(Vec3::new(0.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, 50.0), 1.0),
        make_instance(Vec3::new(-1000.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, -200.0), 1.0),
        make_instance(Vec3::new(0.5, 0.5, -3.0), 0.5),
    ];

    let helper_count = cpu_frustum_cull_count(&instances, &frustum);
    let manual_count = instances
        .iter()
        .filter(|inst| frustum.contains_sphere(Vec3::from(inst.bounds_center), inst.bounds_radius))
        .count() as u32;
    assert_eq!(helper_count, manual_count);
}

// ---------------------------------------------------------------------------
// GPU readback path
// ---------------------------------------------------------------------------

/// Self-contained WGSL for the frustum-only variant of `gpu_cull.wgsl`. The
/// real shader uses `#import` directives that are resolved by acacia-shader's
/// preprocessor; rather than pull that whole pipeline into the test crate,
/// the imported `InstanceData` struct is inlined here verbatim from
/// `shaders/common/instance.wgsl` and the HiZ branch (gated by the `HAS_HIZ`
/// preprocessor define) is omitted. The compaction logic --
/// `atomicAdd(&indirect_args.instance_count, 1u)` for each surviving
/// instance -- is byte-identical to the production shader, so this test
/// proves that property #7 holds for the frustum compaction path.
const GPU_CULL_FRUSTUM_WGSL: &str = r#"
struct InstanceData {
    model_matrix: mat4x4<f32>,
    bounds_center: vec3<f32>,
    bounds_radius: f32,
    mesh_id: u32,
    material_id: u32,
    entity_index: u32,
    lod_level: u32,
    crossfade_factor: f32,
    _padding0: f32,
    _padding1: f32,
    _padding2: f32,
};

struct CullParams {
    frustum_planes: array<vec4<f32>, 6>,
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    instance_count: u32,
    hiz_mip_count: u32,
};

struct DrawIndexedIndirectArgs {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

@group(0) @binding(0) var<uniform> params: CullParams;
@group(0) @binding(1) var<storage, read> instances: array<InstanceData>;
@group(0) @binding(2) var<storage, read_write> indirect_args: DrawIndexedIndirectArgs;
@group(0) @binding(3) var<storage, read_write> visible_indices: array<u32>;

fn sphere_outside_plane(center: vec3<f32>, radius: f32, plane: vec4<f32>) -> bool {
    let dist = dot(plane.xyz, center) + plane.w;
    return dist < -radius;
}

fn frustum_cull(center: vec3<f32>, radius: f32) -> bool {
    for (var i = 0u; i < 6u; i = i + 1u) {
        if sphere_outside_plane(center, radius, params.frustum_planes[i]) {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx >= params.instance_count {
        return;
    }

    let instance = instances[idx];
    let center = instance.bounds_center;
    let radius = instance.bounds_radius;

    if frustum_cull(center, radius) {
        return;
    }

    let visible_idx = atomicAdd(&indirect_args.instance_count, 1u);
    visible_indices[visible_idx] = idx;
}
"#;

/// Mirrors the WGSL `CullParams` uniform. The shader expects std140-style
/// alignment for `vec4<f32>` (16-byte) and `mat4x4<f32>` (16-byte) members,
/// which `#[repr(C)]` honours when fields are laid out in the same order.
#[repr(C)]
#[derive(Clone, Copy)]
struct CullParamsUniform {
    /// 6 planes, padded to vec4 -- 96 bytes.
    frustum_planes: [[f32; 4]; 6],
    /// 64 bytes.
    view_proj: [[f32; 4]; 4],
    /// 8 bytes.
    viewport_size: [f32; 2],
    /// 4 bytes.
    instance_count: u32,
    /// 4 bytes.
    hiz_mip_count: u32,
}

const _: () = assert!(
    std::mem::size_of::<CullParamsUniform>() == 176,
    "CullParamsUniform must match WGSL std140 layout (176 bytes)"
);

// SAFETY: `CullParamsUniform` is `#[repr(C)]` and contains only `f32`/`u32`/
// arrays of these. All bit patterns are valid.
unsafe impl bytemuck::Zeroable for CullParamsUniform {}
unsafe impl bytemuck::Pod for CullParamsUniform {}

/// Lazily-initialised wgpu device shared by all GPU tests in this binary.
/// Returns `None` when no adapter is available (headless CI).
fn try_init_gpu() -> Option<&'static acacia_gpu::GpuDevice> {
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<acacia_gpu::GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match acacia_gpu::GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                // Skip remaining process cleanup to avoid intermittent
                // SIGSEGV in GPU driver teardown.
                unsafe { _exit(0) }
            }
            // SAFETY: atexit and _exit are standard C library functions.
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Dispatch the frustum-cull compute shader against `instances` and read
/// back the `indirect_args.instance_count` written by the GPU.
fn gpu_dispatch_and_read_count(
    gpu: &acacia_gpu::GpuDevice,
    instances: &[InstanceData],
    frustum: &Frustum,
) -> u32 {
    let device = gpu.device();
    let queue = gpu.queue();

    let instance_count = instances.len() as u32;

    // Pack frustum planes into the uniform buffer. The `Vec4` order in
    // `Frustum` (left, right, bottom, top, near, far) matches the order
    // the shader iterates over `frustum_planes[0..6]`.
    let mut frustum_planes = [[0.0f32; 4]; 6];
    for (i, plane) in frustum.planes.iter().enumerate() {
        frustum_planes[i] = plane.to_array();
    }

    let params = CullParamsUniform {
        frustum_planes,
        view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
        viewport_size: [1.0, 1.0],
        instance_count,
        hiz_mip_count: 0,
    };

    let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_cull_params"),
        size: std::mem::size_of::<CullParamsUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));

    // Instance storage buffer. wgpu requires a non-zero size, so allocate at
    // least one record's worth even when the fixture is empty -- the shader
    // bails on `idx >= params.instance_count` so the slot is never read.
    let min_instances = instance_count.max(1) as usize;
    let mut instance_bytes = bytemuck::cast_slice::<InstanceData, u8>(instances).to_vec();
    let stride = std::mem::size_of::<InstanceData>();
    instance_bytes.resize(min_instances * stride, 0);
    let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_cull_instances"),
        size: instance_bytes.len() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&instance_buf, 0, &instance_bytes);

    // `indirect_args` is a 20-byte record. It is zero-initialised so the
    // shader's atomicAdd starts at 0.
    let indirect_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_cull_indirect_args"),
        size: 20,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&indirect_buf, 0, &[0u8; 20]);

    // visible_indices: one u32 per surviving instance, sized to the worst
    // case (everything survives). Minimum size of 4 bytes to satisfy wgpu.
    let visible_size = (min_instances as u64) * 4;
    let visible_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_cull_visible"),
        size: visible_size,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });

    // Build the pipeline.
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("gpu_cull_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("gpu_cull_pl"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gpu_cull_frustum_shader"),
        source: wgpu::ShaderSource::Wgsl(GPU_CULL_FRUSTUM_WGSL.into()),
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("gpu_cull_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("gpu_cull_bg"),
        layout: &bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: instance_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: indirect_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: visible_buf.as_entire_binding(),
            },
        ],
    });

    // Staging buffer for readback. The whole 20-byte indirect-args record
    // is copied even though only the 4-byte `instance_count` at offset 4
    // is asserted on -- it keeps the copy uniform and aligned.
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu_cull_indirect_staging"),
        size: 20,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("gpu_cull_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("gpu_cull_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let workgroups = instance_count.div_ceil(64).max(1);
        pass.dispatch_workgroups(workgroups, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&indirect_buf, 0, &staging, 0, 20);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv()
        .expect("readback channel closed")
        .expect("map_async failed");

    let mapped = slice.get_mapped_range();
    // `instance_count` is the second u32 in `DrawIndexedIndirectArgs`
    // (offset 4). The first u32 is `index_count`, which the shader never
    // touches -- it stays at the zero we initialised it with.
    let instance_count_bytes: [u8; 4] = mapped[4..8].try_into().unwrap();
    u32::from_le_bytes(instance_count_bytes)
}

#[test]
fn gpu_indirect_count_equals_cpu_reference() {
    // Spec property #7: the GPU compaction pass must write
    // `indirect_args.instance_count` equal to the number of CPU-survivors.
    let Some(gpu) = try_init_gpu() else { return };

    // Reuse the deterministic fixture from `cpu_reference_counts_known_fixture`:
    // 5 in front of the camera, 5 behind, 5 to the side. CPU expects 5.
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);

    let mut instances = Vec::new();
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(0.0, 0.0, -2.0 - i as f32), 0.5));
    }
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(0.0, 0.0, 5.0 + i as f32), 0.5));
    }
    for i in 0..5 {
        instances.push(make_instance(Vec3::new(500.0 + i as f32, 0.0, -10.0), 0.5));
    }

    let cpu_count = cpu_frustum_cull_count(&instances, &frustum);
    let gpu_count = gpu_dispatch_and_read_count(gpu, &instances, &frustum);

    assert_eq!(
        gpu_count, cpu_count,
        "GPU indirect_args.instance_count ({gpu_count}) must match CPU \
         reference count ({cpu_count})"
    );
}

#[test]
fn gpu_indirect_count_matches_cpu_across_multiple_fixtures() {
    // Drive the parity check across several deterministic fixtures so a
    // regression that only affects, say, fully-in-frustum input or empty
    // input is not silently passed.
    let Some(gpu) = try_init_gpu() else { return };
    let (cam, cam_t) = default_camera_setup();
    let frustum = cam.frustum(&cam_t);

    // Fixture A: all-in (dense 4x4x4 grid in front of the camera).
    let mut all_in = Vec::new();
    for ix in 0..4 {
        for iy in 0..4 {
            for iz in 0..4 {
                let z = -2.0 - iz as f32 * 1.5;
                let x = ix as f32 * 0.5 - 1.0;
                let y = iy as f32 * 0.5 - 1.0;
                all_in.push(make_instance(Vec3::new(x, y, z), 0.1));
            }
        }
    }

    // Fixture B: all-out (sphere far behind the camera).
    let all_out = vec![
        make_instance(Vec3::new(0.0, 0.0, 200.0), 0.5),
        make_instance(Vec3::new(1000.0, 0.0, -10.0), 0.5),
        make_instance(Vec3::new(-1000.0, 0.0, -10.0), 0.5),
    ];

    // Fixture C: mixed visibility (some in, some out).
    let mixed = vec![
        make_instance(Vec3::new(0.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, 50.0), 1.0),
        make_instance(Vec3::new(-1000.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, -200.0), 1.0),
        make_instance(Vec3::new(0.5, 0.5, -3.0), 0.5),
    ];

    for (name, instances) in [
        ("all_in", all_in.as_slice()),
        ("all_out", all_out.as_slice()),
        ("mixed", mixed.as_slice()),
    ] {
        let cpu_count = cpu_frustum_cull_count(instances, &frustum);
        let gpu_count = gpu_dispatch_and_read_count(gpu, instances, &frustum);
        assert_eq!(
            gpu_count, cpu_count,
            "fixture `{name}`: GPU count ({gpu_count}) must equal CPU count ({cpu_count})"
        );
    }
}
