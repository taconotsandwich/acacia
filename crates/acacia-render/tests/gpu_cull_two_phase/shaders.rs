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

