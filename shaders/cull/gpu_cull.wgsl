// cull/gpu_cull.wgsl - GPU frustum + occlusion culling compute shader
//
// Reads the instance buffer, tests each instance against the view frustum
// (and optionally the HiZ pyramid for occlusion), and writes surviving
// instances to a compacted output buffer along with indirect draw arguments.
//
// Dispatch: ceil(instance_count / 64) workgroups of 64 threads each.
//
// The HiZ occlusion test is enabled by the HAS_HIZ preprocessor define.
// When enabled, instances that survive frustum culling are tested against
// the previous frame's HiZ pyramid. The opt-in TwoPhaseCull path provides
// cs_phase1 and cs_phase2 to recover disocclusions in the same frame.
// Production dispatch uses the single-phase cs_main entry point.

#import "../common/instance.wgsl"
#import "../common/hiz.wgsl"
#import "hiz_test.wgsl"

struct CullParams {
    frustum_planes: array<vec4<f32>, 6>,
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    instance_count: u32,
    hiz_mip_count: u32,
    // Multi-batch only: the instances in each batch's visible_indices segment.
    max_per_batch: u32,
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

// Bindings 2+ depend on the cull variant. The default (single-phase, #3-#5)
// path emits the `indirect_args` + `visible_indices` layout below. The opt-in
// two-phase occlusion path (#14) replaces those with list buffers that pack
// their own count in element [0] (indices from [1]) so each compute dispatch
// stays within the 4-storage-buffer-per-stage limit of downlevel_defaults:
//   TWO_PHASE (phase 1): instances(r,1) visible(rw,2) rejected(rw,3) hiz(r,4)
//   PHASE2    (phase 2): instances(r,1) rejected(r,2) visible(rw,3) hiz(r,4)
#ifdef TWO_PHASE
// Phase 1: survivors -> visible_indices, HiZ-only rejections -> rejected_indices.
@group(0) @binding(2) var<storage, read_write> visible_indices: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> rejected_indices: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> hiz_pyramid: array<f32>;
#else
#ifdef PHASE2
// Phase 2: iterate the rejected list (input), append recoveries to visible.
@group(0) @binding(2) var<storage, read> rejected_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> visible_indices: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> hiz_pyramid: array<f32>;
#else
// Single-batch (#4): one args record; multi-batch (#5): one record per mesh
// batch. The CPU pre-fills index_count/first_index/base_vertex/first_instance
// per batch and zeroes only instance_count; the shader routes each surviving
// instance to batch `mesh_id` and bumps that batch's count via atomicAdd.
// first_instance is non-zero only on devices with INDIRECT_FIRST_INSTANCE, so
// the segments come from params.max_per_batch instead.
#ifdef MULTI_BATCH
@group(0) @binding(2) var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;
#else
@group(0) @binding(2) var<storage, read_write> indirect_args: DrawIndexedIndirectArgs;
#endif
@group(0) @binding(3) var<storage, read_write> visible_indices: array<u32>;

#ifdef HAS_HIZ
@group(0) @binding(4) var<storage, read> hiz_pyramid: array<f32>;
#endif
#endif
#endif

/// Test if a sphere is completely outside a plane.
fn sphere_outside_plane(center: vec3<f32>, radius: f32, plane: vec4<f32>) -> bool {
    let dist = dot(plane.xyz, center) + plane.w;
    return dist < -radius;
}

/// Test a sphere against the 6 frustum planes.
/// Returns true if the sphere should be culled.
fn frustum_cull(center: vec3<f32>, radius: f32) -> bool {
    for (var i = 0u; i < 6u; i = i + 1u) {
        if sphere_outside_plane(center, radius, params.frustum_planes[i]) {
            return true; // culled
        }
    }
    return false; // visible
}

#ifdef HAS_HIZ
/// Sample the HiZ pyramid at a given mip level and UV coordinate.
/// The pyramid is stored as a flat buffer with mip levels laid out sequentially.
fn sample_hiz(uv: vec2<f32>, mip: u32) -> f32 {
    let base = vec2<u32>(u32(params.viewport_size.x), u32(params.viewport_size.y));
    let offset = hiz_mip_offset(base, mip);
    let dims = hiz_mip_dims(base, mip);
    let x = clamp(u32(uv.x * f32(dims.x)), 0u, dims.x - 1u);
    let y = clamp(u32(uv.y * f32(dims.y)), 0u, dims.y - 1u);
    return hiz_pyramid[offset + y * dims.x + x];
}

/// Perform HiZ occlusion culling on a bounding sphere.
/// Returns true if the sphere is occluded and should be culled.
fn hiz_cull(center: vec3<f32>, radius: f32) -> bool {
    let rect = project_sphere_to_screen_rect(
        center, radius, params.view_proj, params.viewport_size
    );

    // Degenerate rect means sphere covers entire screen -- don't cull.
    let rect_size = rect.zw - rect.xy;
    if rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return false;
    }

    let mip = min(select_hiz_mip(rect, params.viewport_size), params.hiz_mip_count - 1u);

    // Sample the HiZ at the center of the projected rect at the selected mip.
    // This is a conservative single-sample test. A more precise test would
    // check all four corners of the rect (2x2 block), but the single-sample
    // approach is faster and still conservative enough for most use cases.
    let sample_uv = (rect.xy + rect.zw) * 0.5;
    let hiz_depth = sample_hiz(sample_uv, mip);

    let nearest_depth = sphere_nearest_depth(center, radius, params.view_proj);

    return hiz_occlusion_test(nearest_depth, hiz_depth);
}
#endif

#ifdef TWO_PHASE
// Two-phase occlusion, phase 1 (#14). Identical frustum + HiZ tests as cs_main,
// but instead of silently dropping an instance that passes frustum yet fails
// the (PRIOR-frame) HiZ test, it appends that instance to `rejected_indices`
// for phase 2 to re-test against the rebuilt pyramid. Survivors append to
// `visible_indices`. Each list packs its running count in element [0]; indices
// start at [1]. Frustum rejections are dropped (genuinely off-screen instances
// can never be disocclusions, so they are not recoverable).
@compute @workgroup_size(64, 1, 1)
fn cs_phase1(@builtin(global_invocation_id) gid: vec3<u32>) {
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
        let r = atomicAdd(&rejected_indices[0], 1u);
        atomicStore(&rejected_indices[1u + r], idx);
        return;
    }

    let v = atomicAdd(&visible_indices[0], 1u);
    atomicStore(&visible_indices[1u + v], idx);
}
#else
#ifdef PHASE2
// Two-phase occlusion, phase 2 (#14). The input set is the `rejected_indices`
// list phase 1 produced (count in [0], indices from [1]); frustum is already
// known to pass for every entry, so only the HiZ test is applied -- this time
// against the FRESH pyramid rebuilt from the phase-1 draws. Any rejected
// instance the fresh pyramid no longer occludes is a genuine disocclusion and
// is appended to `visible_indices` (count in [0]), recovering it the same frame
// rather than after a one-frame lag.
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

    if hiz_cull(center, radius) {
        return;
    }

    let v = atomicAdd(&visible_indices[0], 1u);
    atomicStore(&visible_indices[1u + v], idx);
}
#else
@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx >= params.instance_count {
        return;
    }

    let instance = instances[idx];
    let center = instance.bounds_center;
    let radius = instance.bounds_radius;

    // Frustum test
    if frustum_cull(center, radius) {
        return;
    }

    // HiZ occlusion test (uses previous frame's depth pyramid)
    #ifdef HAS_HIZ
    if hiz_cull(center, radius) {
        return;
    }
    #endif

    // Instance survived culling -- append to the visible list.
    #ifdef MULTI_BATCH
    // Route to the batch named by this instance's mesh_id. The batch owns the
    // visible_indices segment starting at b * max_per_batch. The draw selects
    // that segment through first_instance where the device allows a non-zero
    // one, and through the segment's binding offset where it does not.
    let b = instances[idx].mesh_id;
    let base = b * params.max_per_batch;
    let local = atomicAdd(&indirect_args[b].instance_count, 1u);
    visible_indices[base + local] = idx;
    #else
    let visible_idx = atomicAdd(&indirect_args.instance_count, 1u);
    visible_indices[visible_idx] = idx;
    #endif
}
#endif
#endif
