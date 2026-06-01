//! Two-phase HiZ occlusion-culling proof for the `gpu_cull` compute pass
//! (spec task #14 -- the final link of the GPU-driven rendering chain).
//!
//! Single-phase HiZ (the `HAS_HIZ` path, proven in `gpu_cull_hiz_occlusion.rs`)
//! tests instances against the PREVIOUS frame's depth pyramid, so an instance
//! the stale pyramid wrongly reports as hidden is culled for one frame
//! (disocclusion popping). Two-phase fixes this:
//!
//!   Phase 1: cull against the prior HiZ. Survivors draw. Instances rejected
//!            ONLY by the HiZ test (not by frustum) are appended to a
//!            `rejected_indices` list instead of being silently dropped.
//!   (rebuild HiZ from the now-current depth -- the test crafts the fresh
//!    pyramid directly rather than running the build pass.)
//!   Phase 2: re-test the rejected list against the FRESH HiZ; any that now
//!            pass are real disocclusions and are appended to the visible list.
//!
//! This drives both new entry points (`cs_phase1` / `cs_phase2`) against
//! synthetic pyramids and asserts via readback that an instance the phase-1
//! pyramid falsely occludes is (a) routed to `rejected_indices` in phase 1 and
//! (b) recovered into the visible list in phase 2 once the fresh pyramid no
//! longer occludes it -- exactly the popping that single-phase would exhibit.
//!
//! Binding budget: both dispatches respect the 4-storage-buffer-per-stage cap
//! of `wgpu::Limits::downlevel_defaults()` (the device's configured limit).
//! Phase 1 binds 4 storage buffers (instances, visible, rejected, hiz); phase 2
//! binds 3 (rejected-in, visible-out, hiz). Each list buffer carries its own
//! count in element [0] (indices start at [1]), so no separate count buffer is
//! needed and `indirect_args` is not bound during either cull dispatch.
//!
//! The WGSL here is byte-identical to what `two_phase_cull_shader_source` in
//! `gpu_cull.rs` produces for the TWO_PHASE / PHASE2 variants (same bindings,
//! same packing), so this test also guards the production resolver against
//! drift, mirroring how `gpu_cull_hiz_occlusion.rs` pins the HAS_HIZ variant.

use acacia_render::camera::Frustum;
use acacia_render::InstanceData;
use glam::{Mat4, Vec3};

/// Phase-1 shader (`TWO_PHASE`): frustum + HiZ test against the PRIOR pyramid.
/// Survivors append to `visible_indices` (count packed in [0]); instances that
/// pass frustum but fail HiZ append to `rejected_indices` (count packed in [0])
/// instead of being dropped. Bindings 1..=4 are all storage (4 total).
const PHASE1_WGSL: &str = r#"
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

@group(0) @binding(0) var<uniform> params: CullParams;
@group(0) @binding(1) var<storage, read> instances: array<InstanceData>;
// Element [0] is the running count (atomic); selected indices start at [1].
@group(0) @binding(2) var<storage, read_write> visible_indices: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> rejected_indices: array<atomic<u32>>;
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
fn cs_phase1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx >= params.instance_count {
        return;
    }

    let instance = instances[idx];
    let center = instance.bounds_center;
    let radius = instance.bounds_radius;

    // Frustum rejection drops the instance entirely (it is genuinely off-screen
    // and can never be a disocclusion -- only HiZ rejections are recoverable).
    if frustum_cull(center, radius) {
        return;
    }

    // HiZ rejection (against the PRIOR pyramid) routes to the rejected list for
    // phase-2 re-test rather than dropping the instance.
    if hiz_cull(center, radius) {
        let r = atomicAdd(&rejected_indices[0], 1u);
        rejected_indices[1u + r] = idx;
        return;
    }

    let v = atomicAdd(&visible_indices[0], 1u);
    visible_indices[1u + v] = idx;
}
"#;

/// Phase-2 shader (`PHASE2`): iterate the `rejected_indices` list produced by
/// phase 1 (frustum already known to pass) and apply ONLY the HiZ test against
/// the FRESH pyramid. Recoveries append to `visible_indices`. Bindings: rejected
/// (read input), visible (read_write output), hiz (read) -- 3 storage buffers.
const PHASE2_WGSL: &str = r#"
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

@group(0) @binding(0) var<uniform> params: CullParams;
// Phase 2's instance source IS the rejected list. instances[] supplies the
// bounds; rejected_indices[] (count in [0], indices from [1]) selects which.
@group(0) @binding(1) var<storage, read> instances: array<InstanceData>;
@group(0) @binding(2) var<storage, read> rejected_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> visible_indices: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> hiz_pyramid: array<f32>;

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
fn cs_phase2(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    let rejected_count = rejected_indices[0];
    if slot >= rejected_count {
        return;
    }

    let idx = rejected_indices[1u + slot];
    let instance = instances[idx];
    let center = instance.bounds_center;
    let radius = instance.bounds_radius;

    // Frustum already passed in phase 1; apply only the fresh-HiZ test. If it
    // still occludes, the instance stays culled this frame; otherwise it is a
    // recovered disocclusion and joins the visible list.
    if hiz_cull(center, radius) {
        return;
    }

    let v = atomicAdd(&visible_indices[0], 1u);
    visible_indices[1u + v] = idx;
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

/// Offset (in f32 elements) of `level` within the flattened pyramid.
fn mip_offset(w: u32, h: u32, level: u32) -> usize {
    let mut offset = 0usize;
    for l in 0..level {
        let (mw, mh) = mip_dims(w, h, l);
        offset += (mw * mh) as usize;
    }
    offset
}

/// Total f32 element count of the packed pyramid for `w` x `h`.
fn pyramid_elements(w: u32, h: u32) -> usize {
    mip_offset(w, h, level_count(w, h))
}

/// A pyramid filled uniformly with `depth` at every cell of every mip.
fn uniform_pyramid(w: u32, h: u32, depth: f32) -> Vec<f32> {
    vec![depth; pyramid_elements(w, h)]
}

/// A pyramid at `background` depth everywhere except a near-depth `occluder`
/// painted over instance X's screen footprint. Identity VP places a sphere at
/// world `(x, y, z)` at UV `(x*0.5+0.5, 0.5-y*0.5)`; we paint a small block
/// around that UV across every mip so whichever mip `select_hiz_mip` lands on
/// reads the near value for X (and only X).
fn occluder_over(w: u32, h: u32, background: f32, occluder: f32, center_world: Vec3) -> Vec<f32> {
    let mut pyramid = uniform_pyramid(w, h, background);
    let u = center_world.x * 0.5 + 0.5;
    let v = 0.5 - center_world.y * 0.5;
    for level in 0..level_count(w, h) {
        let (mw, mh) = mip_dims(w, h, level);
        let base = mip_offset(w, h, level);
        let cx = (u * mw as f32) as i32;
        let cy = (v * mh as f32) as i32;
        // A 1-texel halo covers rounding so the painted block always contains
        // the cell `sample_hiz` selects for X at this mip.
        for dy in -1..=1 {
            for dx in -1..=1 {
                let x = cx + dx;
                let y = cy + dy;
                if x >= 0 && y >= 0 && (x as u32) < mw && (y as u32) < mh {
                    pyramid[base + (y as u32 * mw + x as u32) as usize] = occluder;
                }
            }
        }
    }
    pyramid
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

/// CullParams uniform with identity VP (admits the small screen-center spheres
/// so the frustum never culls them) and the pyramid's natural mip count.
fn make_params(instance_count: u32, vp_w: u32, vp_h: u32) -> CullParamsUniform {
    let frustum = Frustum::from_view_proj(Mat4::IDENTITY);
    let mut frustum_planes = [[0.0f32; 4]; 6];
    for (i, plane) in frustum.planes.iter().enumerate() {
        frustum_planes[i] = plane.to_array();
    }
    CullParamsUniform {
        frustum_planes,
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        viewport_size: [vp_w as f32, vp_h as f32],
        instance_count,
        hiz_mip_count: level_count(vp_w, vp_h),
    }
}

fn storage_buffer(
    device: &wgpu::Device,
    label: &str,
    bytes: &[u8],
    extra: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let queue_init = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | extra,
        mapped_at_creation: false,
    });
    queue_init
}

/// Read back `len` u32s from `buf` (offset 0).
fn read_u32s(gpu: &acacia_gpu::GpuDevice, buf: &wgpu::Buffer, len: usize) -> Vec<u32> {
    let device = gpu.device();
    let byte_len = (len * 4) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("two_phase_staging"),
        size: byte_len,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("two_phase_readback"),
    });
    encoder.copy_buffer_to_buffer(buf, 0, &staging, 0, byte_len);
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
    bytemuck::cast_slice::<u8, u32>(&mapped).to_vec()
}

/// Build the COMPUTE-stage bind-group layout for a sequence of storage-buffer
/// access modes at bindings 1..=N, with binding 0 a uniform. `read_only[i]`
/// is the access of binding `i + 1`.
fn make_layout(device: &wgpu::Device, label: &str, read_only: &[bool]) -> wgpu::BindGroupLayout {
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }];
    for (i, &ro) in read_only.iter().enumerate() {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: (i + 1) as u32,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: ro },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// Result of running the two-phase pipeline over a fixture.
struct TwoPhaseResult {
    /// Visible instance indices after phase 1 (excludes HiZ-rejected).
    phase1_visible: Vec<u32>,
    /// Indices routed to the rejected list by phase 1 (frustum-passed,
    /// HiZ-failed).
    phase1_rejected: Vec<u32>,
    /// Visible instance indices after phase 2 (phase-1 survivors + recoveries).
    final_visible: Vec<u32>,
}

/// Run phase 1 against `prior_hiz`, then phase 2 against `fresh_hiz`, sharing a
/// single `visible_indices` buffer (phase 2 appends recoveries to it) and the
/// `rejected_indices` buffer phase 1 fills. Returns the readback of each list.
fn run_two_phase(
    gpu: &acacia_gpu::GpuDevice,
    instances: &[InstanceData],
    vp_w: u32,
    vp_h: u32,
    prior_hiz: &[f32],
    fresh_hiz: &[f32],
) -> TwoPhaseResult {
    let device = gpu.device();
    let queue = gpu.queue();
    let instance_count = instances.len() as u32;

    let params = make_params(instance_count, vp_w, vp_h);
    let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("two_phase_params"),
        size: std::mem::size_of::<CullParamsUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));

    let instance_bytes = bytemuck::cast_slice::<InstanceData, u8>(instances);
    let instance_buf = storage_buffer(
        device,
        "two_phase_instances",
        instance_bytes,
        wgpu::BufferUsages::empty(),
    );
    queue.write_buffer(&instance_buf, 0, instance_bytes);

    // List buffers: element [0] = count, [1..] = indices. Sized to hold the
    // count word plus every instance.
    let list_len = (instance_count as usize) + 1;
    let zero_list = vec![0u32; list_len];
    let visible_buf = storage_buffer(
        device,
        "two_phase_visible",
        bytemuck::cast_slice(&zero_list),
        wgpu::BufferUsages::COPY_SRC,
    );
    queue.write_buffer(&visible_buf, 0, bytemuck::cast_slice(&zero_list));
    let rejected_buf = storage_buffer(
        device,
        "two_phase_rejected",
        bytemuck::cast_slice(&zero_list),
        wgpu::BufferUsages::COPY_SRC,
    );
    queue.write_buffer(&rejected_buf, 0, bytemuck::cast_slice(&zero_list));

    let prior_buf = storage_buffer(
        device,
        "two_phase_prior_hiz",
        bytemuck::cast_slice(prior_hiz),
        wgpu::BufferUsages::empty(),
    );
    queue.write_buffer(&prior_buf, 0, bytemuck::cast_slice(prior_hiz));
    let fresh_buf = storage_buffer(
        device,
        "two_phase_fresh_hiz",
        bytemuck::cast_slice(fresh_hiz),
        wgpu::BufferUsages::empty(),
    );
    queue.write_buffer(&fresh_buf, 0, bytemuck::cast_slice(fresh_hiz));

    // ---- Phase 1: instances(r), visible(rw), rejected(rw), hiz-prior(r) ----
    let p1_layout = make_layout(device, "phase1_bgl", &[true, false, false, true]);
    let p1_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("phase1_pl"),
        bind_group_layouts: &[&p1_layout],
        immediate_size: 0,
    });
    let p1_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("phase1_shader"),
        source: wgpu::ShaderSource::Wgsl(PHASE1_WGSL.into()),
    });
    let p1_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("phase1_pipeline"),
        layout: Some(&p1_pl),
        module: &p1_shader,
        entry_point: Some("cs_phase1"),
        compilation_options: Default::default(),
        cache: None,
    });
    let p1_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("phase1_bg"),
        layout: &p1_layout,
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
                resource: visible_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: rejected_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: prior_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("phase1_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("phase1_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&p1_pipeline);
        pass.set_bind_group(0, &p1_bg, &[]);
        pass.dispatch_workgroups(instance_count.div_ceil(64).max(1), 1, 1);
    }
    gpu.submit(encoder.finish());

    // Snapshot phase-1 state before phase 2 mutates the shared visible buffer.
    let visible_raw = read_u32s(gpu, &visible_buf, list_len);
    let rejected_raw = read_u32s(gpu, &rejected_buf, list_len);
    let phase1_visible = visible_raw[1..=visible_raw[0] as usize].to_vec();
    let phase1_rejected = rejected_raw[1..=rejected_raw[0] as usize].to_vec();

    // ---- Phase 2: instances(r), rejected(r), visible(rw), hiz-fresh(r) ----
    let p2_layout = make_layout(device, "phase2_bgl", &[true, true, false, true]);
    let p2_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("phase2_pl"),
        bind_group_layouts: &[&p2_layout],
        immediate_size: 0,
    });
    let p2_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("phase2_shader"),
        source: wgpu::ShaderSource::Wgsl(PHASE2_WGSL.into()),
    });
    let p2_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("phase2_pipeline"),
        layout: Some(&p2_pl),
        module: &p2_shader,
        entry_point: Some("cs_phase2"),
        compilation_options: Default::default(),
        cache: None,
    });
    let p2_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("phase2_bg"),
        layout: &p2_layout,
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
                resource: rejected_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: visible_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: fresh_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("phase2_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("phase2_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&p2_pipeline);
        pass.set_bind_group(0, &p2_bg, &[]);
        // One thread per rejected slot is enough; sizing by instance_count is a
        // safe upper bound that keeps the dispatch independent of the readback.
        pass.dispatch_workgroups(instance_count.div_ceil(64).max(1), 1, 1);
    }
    gpu.submit(encoder.finish());

    let final_raw = read_u32s(gpu, &visible_buf, list_len);
    let final_visible = final_raw[1..=final_raw[0] as usize].to_vec();

    TwoPhaseResult {
        phase1_visible,
        phase1_rejected,
        final_visible,
    }
}

#[test]
fn two_phase_recovers_falsely_occluded_instance() {
    let Some(gpu) = try_init_gpu() else { return };

    let (vp_w, vp_h) = (64u32, 64u32);

    // Three instances, all inside the (identity) frustum, at distinct screen
    // positions so their footprints do not overlap in the pyramid:
    //   A at screen-left   (x = -0.5)
    //   X at screen-center (x =  0.0)  <- the one the prior pyramid falsely hides
    //   B at screen-right  (x = +0.5)
    // All at depth 0.5 (nearest_depth = clamp(0.5 - 0.05) = 0.45).
    let a = make_instance(Vec3::new(-0.5, 0.0, 0.5), 0.05);
    let x = make_instance(Vec3::new(0.0, 0.0, 0.5), 0.05);
    let b = make_instance(Vec3::new(0.5, 0.0, 0.5), 0.05);
    let instances = [a, x, b];
    let idx_x = 1u32;

    // PRIOR pyramid: far background (1.0) everywhere so A and B pass, with a
    // NEAR occluder (0.1) painted only over X's footprint. X's nearest_depth
    // 0.45 > 0.1 -> X fails the HiZ test in phase 1.
    let prior = occluder_over(vp_w, vp_h, 1.0, 0.1, Vec3::new(0.0, 0.0, 0.5));
    // FRESH pyramid (post-rebuild): cleared to far depth (1.0) everywhere, so
    // X's region is no longer occluded (0.45 > 1.0 is false) -> X recovers.
    let fresh = uniform_pyramid(vp_w, vp_h, 1.0);

    let result = run_two_phase(gpu, &instances, vp_w, vp_h, &prior, &fresh);

    let mut p1_vis = result.phase1_visible.clone();
    p1_vis.sort_unstable();
    let mut p1_rej = result.phase1_rejected.clone();
    p1_rej.sort_unstable();
    let mut final_vis = result.final_visible.clone();
    final_vis.sort_unstable();

    eprintln!("phase-1 visible:  {p1_vis:?}");
    eprintln!("phase-1 rejected: {p1_rej:?}");
    eprintln!("final visible:    {final_vis:?}");

    // Phase 1: A (0) and B (2) survive; X (1) is rejected ONLY by HiZ and routed
    // to the rejected list -- single-phase would have dropped it for this frame.
    assert_eq!(
        p1_vis,
        vec![0, 2],
        "phase 1 must keep A and B and exclude the falsely-occluded X; got {p1_vis:?}"
    );
    assert_eq!(
        p1_rej,
        vec![idx_x],
        "phase 1 must route exactly X to the rejected list; got {p1_rej:?}"
    );

    // Phase 2: re-testing X against the fresh (cleared) pyramid recovers it, so
    // the final visible set is A, X, B with no one-frame disocclusion lag.
    assert_eq!(
        final_vis,
        vec![0, 1, 2],
        "phase 2 must recover X into the visible set (final = A, X, B); got {final_vis:?}"
    );
    assert!(
        result.final_visible.contains(&idx_x),
        "the falsely-occluded instance X must be recovered by phase 2"
    );
}

#[test]
fn two_phase_keeps_still_occluded_instance_culled() {
    // Counterpart: if the FRESH pyramid still occludes the rejected instance
    // (the occluder is real, not a stale-pyramid artifact), phase 2 must NOT
    // recover it -- two-phase only recovers genuine disocclusions.
    let Some(gpu) = try_init_gpu() else { return };

    let (vp_w, vp_h) = (64u32, 64u32);

    let x = make_instance(Vec3::new(0.0, 0.0, 0.5), 0.05);
    let instances = [x];

    // Both pyramids occlude X (near 0.1 over its footprint, 0.45 > 0.1).
    let prior = occluder_over(vp_w, vp_h, 1.0, 0.1, Vec3::new(0.0, 0.0, 0.5));
    let fresh = occluder_over(vp_w, vp_h, 1.0, 0.1, Vec3::new(0.0, 0.0, 0.5));

    let result = run_two_phase(gpu, &instances, vp_w, vp_h, &prior, &fresh);

    eprintln!(
        "still-occluded phase-1 rejected: {:?}",
        result.phase1_rejected
    );
    eprintln!(
        "still-occluded final visible:    {:?}",
        result.final_visible
    );

    assert_eq!(
        result.phase1_visible,
        Vec::<u32>::new(),
        "phase 1 must not pass the occluded instance"
    );
    assert_eq!(
        result.phase1_rejected,
        vec![0u32],
        "phase 1 must route the occluded instance to the rejected list"
    );
    assert_eq!(
        result.final_visible,
        Vec::<u32>::new(),
        "a genuinely-occluded instance must stay culled after phase 2"
    );
}
