//! HiZ occlusion-culling proof for the `gpu_cull` compute pass.
//!
//! Companion to `gpu_cull_cpu_parity.rs` (which covers the frustum-only path).
//! This drives the HAS_HIZ variant of `shaders/cull/gpu_cull.wgsl` against a
//! synthetic HiZ pyramid filled with a known min-depth, and asserts that an
//! instance whose nearest depth lands *behind* the occluder is culled while
//! the same instance placed *in front* of the occluder survives.
//!
//! The WGSL here is the production shader with its `#import`s inlined verbatim
//! (`instance.wgsl` + `hiz_test.wgsl`, HAS_HIZ branch kept) -- byte-identical
//! to what `cull_shader_source(true)` produces in `gpu_cull.rs`, including
//! `@binding(4)` for the pyramid. As with the parity test, the GPU path is
//! gated on adapter availability so headless CI skips rather than fails.

use acacia_render::camera::Frustum;
use acacia_render::InstanceData;
use glam::{Mat4, Vec3};

/// Production `gpu_cull.wgsl` with `#import`s inlined and the HAS_HIZ branch
/// retained. `InstanceData` and the `hiz_test` helpers are copied verbatim
/// from `shaders/common/instance.wgsl` and `shaders/cull/hiz_test.wgsl`.
const GPU_CULL_HIZ_WGSL: &str = r#"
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
@group(0) @binding(4) var<storage, read> hiz_pyramid: array<f32>;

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

fn project_sphere_to_screen_rect(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
) -> vec4<f32> {
    let clip = view_proj * vec4<f32>(center, 1.0);
    if clip.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 1.0, 1.0);
    }
    let ndc = clip.xyz / clip.w;
    let distance = clip.w;
    let proj_radius = radius / distance;
    let center_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let extent = vec2<f32>(proj_radius, proj_radius);
    let min_uv = clamp(center_uv - extent, vec2<f32>(0.0), vec2<f32>(1.0));
    let max_uv = clamp(center_uv + extent, vec2<f32>(0.0), vec2<f32>(1.0));
    return vec4<f32>(min_uv, max_uv);
}

fn select_hiz_mip(rect: vec4<f32>, viewport_size: vec2<f32>) -> u32 {
    let size_pixels = (rect.zw - rect.xy) * viewport_size;
    let max_dim = max(size_pixels.x, size_pixels.y);
    if max_dim <= 0.0 {
        return 0u;
    }
    return u32(ceil(log2(max_dim)));
}

fn sphere_nearest_depth(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
) -> f32 {
    let clip_center = view_proj * vec4<f32>(center, 1.0);
    if clip_center.w <= 0.0 {
        return 0.0;
    }
    let clip_near = view_proj * vec4<f32>(center, 1.0);
    let dz = view_proj[2][2] * radius;
    let dw = view_proj[3][2] * radius;
    let near_z = clip_near.z - dz;
    let near_w = clip_near.w - dw;
    if near_w <= 0.0 {
        return 0.0;
    }
    return clamp(near_z / near_w, 0.0, 1.0);
}

fn hiz_occlusion_test(nearest_depth: f32, hiz_depth: f32) -> bool {
    return nearest_depth > hiz_depth;
}

fn sample_hiz(uv: vec2<f32>, mip: u32) -> f32 {
    var offset = 0u;
    let base_w = u32(params.viewport_size.x);
    let base_h = u32(params.viewport_size.y);
    for (var i = 0u; i < mip; i = i + 1u) {
        let w = max(base_w >> i, 1u);
        let h = max(base_h >> i, 1u);
        offset = offset + w * h;
    }
    let mip_w = max(base_w >> mip, 1u);
    let mip_h = max(base_h >> mip, 1u);
    let x = clamp(u32(uv.x * f32(mip_w)), 0u, mip_w - 1u);
    let y = clamp(u32(uv.y * f32(mip_h)), 0u, mip_h - 1u);
    return hiz_pyramid[offset + y * mip_w + x];
}

fn hiz_cull(center: vec3<f32>, radius: f32) -> bool {
    let rect = project_sphere_to_screen_rect(
        center, radius, params.view_proj, params.viewport_size
    );
    let rect_size = rect.zw - rect.xy;
    if rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return false;
    }
    let mip = min(select_hiz_mip(rect, params.viewport_size), params.hiz_mip_count - 1u);
    let sample_uv = (rect.xy + rect.zw) * 0.5;
    let hiz_depth = sample_hiz(sample_uv, mip);
    let nearest_depth = sphere_nearest_depth(center, radius, params.view_proj);
    return hiz_occlusion_test(nearest_depth, hiz_depth);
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

    if hiz_cull(center, radius) {
        return;
    }

    let visible_idx = atomicAdd(&indirect_args.instance_count, 1u);
    visible_indices[visible_idx] = idx;
}
"#;

/// Mirrors the WGSL `CullParams` uniform (176-byte std140 layout).
#[repr(C)]
#[derive(Clone, Copy)]
struct CullParamsUniform {
    frustum_planes: [[f32; 4]; 6],
    view_proj: [[f32; 4]; 4],
    viewport_size: [f32; 2],
    instance_count: u32,
    hiz_mip_count: u32,
}

const _: () = assert!(std::mem::size_of::<CullParamsUniform>() == 176);

// SAFETY: `#[repr(C)]` POD of f32/u32; all bit patterns valid.
unsafe impl bytemuck::Zeroable for CullParamsUniform {}
unsafe impl bytemuck::Pod for CullParamsUniform {}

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

/// Per-mip dimensions, matching `mip_dims` in `acacia-post::hiz` and the
/// `max(base >> level, 1)` rule in `sample_hiz`.
fn mip_dims(w: u32, h: u32, level: u32) -> (u32, u32) {
    ((w >> level).max(1), (h >> level).max(1))
}

/// Number of pyramid levels for `w` x `h` (uncapped -- the test viewport is
/// small enough that the natural level count is well under any sane cap).
fn level_count(w: u32, h: u32) -> u32 {
    let max_dim = w.max(h);
    (max_dim as f32).log2().floor() as u32 + 1
}

/// Total f32 element count of the packed pyramid for `w` x `h`.
fn pyramid_elements(w: u32, h: u32) -> usize {
    let mut total = 0usize;
    for level in 0..level_count(w, h) {
        let (mw, mh) = mip_dims(w, h, level);
        total += (mw * mh) as usize;
    }
    total
}

/// Lazily-initialised shared wgpu device. `None` on headless CI.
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
                unsafe { _exit(0) }
            }
            // SAFETY: standard C library functions.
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

/// Dispatch the HAS_HIZ cull variant against `instances` with a pyramid whose
/// every cell holds `hiz_fill` as the min-depth, and read back the surviving
/// `indirect_args.instance_count`. Uses identity `view_proj`, so a sphere at
/// `(0, 0, z)` projects to screen-center with `nearest_depth = clamp(z - r)`.
fn gpu_cull_with_hiz(
    gpu: &acacia_gpu::GpuDevice,
    instances: &[InstanceData],
    vp_w: u32,
    vp_h: u32,
    hiz_fill: f32,
) -> u32 {
    let device = gpu.device();
    let queue = gpu.queue();

    let instance_count = instances.len() as u32;

    // Identity VP: an axis-aligned clip-space box [-1,1]^3 admits all the
    // small spheres we place near screen-center, isolating the HiZ test.
    let frustum = Frustum::from_view_proj(Mat4::IDENTITY);
    let mut frustum_planes = [[0.0f32; 4]; 6];
    for (i, plane) in frustum.planes.iter().enumerate() {
        frustum_planes[i] = plane.to_array();
    }

    let params = CullParamsUniform {
        frustum_planes,
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        viewport_size: [vp_w as f32, vp_h as f32],
        instance_count,
        hiz_mip_count: level_count(vp_w, vp_h),
    };
    let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_params"),
        size: std::mem::size_of::<CullParamsUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));

    let min_instances = instance_count.max(1) as usize;
    let mut instance_bytes = bytemuck::cast_slice::<InstanceData, u8>(instances).to_vec();
    let stride = std::mem::size_of::<InstanceData>();
    instance_bytes.resize(min_instances * stride, 0);
    let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_instances"),
        size: instance_bytes.len() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&instance_buf, 0, &instance_bytes);

    let indirect_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_indirect_args"),
        size: 20,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&indirect_buf, 0, &[0u8; 20]);

    let visible_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_visible"),
        size: (min_instances as u64) * 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });

    // Synthetic pyramid: every element = hiz_fill. Packed mip 0 first, using
    // the documented layout so any (mip, cell) the shader selects reads the
    // same min-depth.
    let pyramid: Vec<f32> = vec![hiz_fill; pyramid_elements(vp_w, vp_h)];
    let hiz_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_pyramid"),
        size: (pyramid.len() * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&hiz_buf, 0, bytemuck::cast_slice(&pyramid));

    // Layout mirrors `gpu_cull.rs` on the HiZ path: bindings 0-3 plus the
    // read-only pyramid at binding 4.
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hiz_cull_bgl"),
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
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("hiz_cull_pl"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("hiz_cull_shader"),
        source: wgpu::ShaderSource::Wgsl(GPU_CULL_HIZ_WGSL.into()),
    });

    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("hiz_cull_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hiz_cull_bg"),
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
            wgpu::BindGroupEntry {
                binding: 4,
                resource: hiz_buf.as_entire_binding(),
            },
        ],
    });

    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hiz_cull_staging"),
        size: 20,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("hiz_cull_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("hiz_cull_pass"),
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
    let count_bytes: [u8; 4] = mapped[4..8].try_into().unwrap();
    u32::from_le_bytes(count_bytes)
}

#[test]
fn hiz_occludes_far_instance_but_not_near() {
    let Some(gpu) = try_init_gpu() else { return };

    let (vp_w, vp_h) = (64u32, 64u32);

    // Identity VP places both spheres at screen-center (0.5, 0.5):
    //   near: nearest_depth = clamp(0.10 - 0.05) = 0.05
    //   far:  nearest_depth = clamp(0.90 - 0.05) = 0.85
    let near = make_instance(Vec3::new(0.0, 0.0, 0.10), 0.05);
    let far = make_instance(Vec3::new(0.0, 0.0, 0.90), 0.05);
    let instances = [near, far];

    // Sanity: with no occluder (pyramid at max depth 1.0) both survive --
    // proves the two fixtures pass frustum culling and are not pre-culled.
    let survivors_open = gpu_cull_with_hiz(gpu, &instances, vp_w, vp_h, 1.0);
    assert_eq!(
        survivors_open, 2,
        "with an empty (far) HiZ both instances must survive; got {survivors_open}"
    );

    // Occluder at depth 0.5 across the whole screen. The far instance
    // (0.85 > 0.5) is occluded; the near instance (0.05 > 0.5 is false)
    // is in front of the occluder and survives.
    let survivors_occluded = gpu_cull_with_hiz(gpu, &instances, vp_w, vp_h, 0.5);
    assert_eq!(
        survivors_occluded, 1,
        "HiZ at 0.5 must cull only the far instance (expected 1 survivor); got {survivors_occluded}"
    );
}

#[test]
fn hiz_culls_every_instance_behind_a_full_screen_occluder() {
    let Some(gpu) = try_init_gpu() else { return };

    let (vp_w, vp_h) = (64u32, 64u32);

    // Four spheres at screen-center, all behind a depth-0.5 occluder
    // (nearest_depth in {0.55..0.85} > 0.5), so all four must be culled.
    let instances: Vec<InstanceData> = [0.60f32, 0.70, 0.80, 0.90]
        .iter()
        .map(|&z| make_instance(Vec3::new(0.0, 0.0, z), 0.05))
        .collect();

    let survivors = gpu_cull_with_hiz(gpu, &instances, vp_w, vp_h, 0.5);
    assert_eq!(
        survivors, 0,
        "all four instances sit behind the occluder and must be culled; got {survivors}"
    );

    // The same four in front of the occluder (depth pushed to 1.0) all live.
    let survivors_open = gpu_cull_with_hiz(gpu, &instances, vp_w, vp_h, 1.0);
    assert_eq!(
        survivors_open, 4,
        "no occluder -> all survive; got {survivors_open}"
    );
}
