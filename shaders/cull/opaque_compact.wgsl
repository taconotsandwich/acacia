// cull/opaque_compact.wgsl - Compact visible instances and run two-phase HiZ occlusion
//
// Default variant (`cs_main`): reads InstanceData from InstanceTable, filters by:
// - cull_mode == 0: main-view VisibilityBitset3D bits packed at the head of `compact_input`
// - cull_mode == 1: extra camera / probe capture frustum and `culling_mask`
// - cull_mode == 2: shadow view frustum union across `view_count` views (1..=8)
// - cull_mode == 3: phase-2 disocclusion list (`compact_input[0]` holds rejected count)
// increments each batch's `DrawIndexedIndirectArgs.instance_count`, and writes
// surviving InstanceData (with baked GI overrides applied) into `compacted_instances`.
//
// `HIZ_OCCLUSION` + `HIZ_PHASE1` (`cs_hiz_phase1`): tests visible main-view items
// against the prior frame's HiZ max-depth pyramid, marks occluded items with
// `CULLED_SENTINEL` in `phase1_input`, and appends them to `phase2_input` when
// `phase2_items_word_offset > 0`.
//
// `HIZ_OCCLUSION` + `HIZ_PHASE2` (`cs_hiz_phase2`): re-tests `phase2_input`
// against the freshly rebuilt mid-frame HiZ pyramid and marks items that remain
// occluded with `CULLED_SENTINEL`.
//
// Every variant uses at most 4 storage buffers + 1 uniform to fit downlevel_defaults.

#import "../common/instance.wgsl"

const ALWAYS_VISIBLE: u32 = 0xFFFFFFFFu;
const CULLED_SENTINEL: u32 = 0xFFFFFFFEu;
const KEEP_GI: u32 = 0xFFFFFFFFu;

#ifdef HIZ_OCCLUSION

#import "../common/hiz.wgsl"
#import "hiz_test.wgsl"

struct HiZCompactParams {
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    hiz_mip_count: u32,
    item_count: u32,
    visibility_word_count: u32,
    items_word_offset: u32,
    phase2_items_word_offset: u32,
    hiz_batch_limit: u32,
};

@group(0) @binding(0) var<uniform> hiz_params: HiZCompactParams;
@group(0) @binding(1) var<storage, read> instance_table: array<InstanceData>;
@group(0) @binding(2) var<storage, read> hiz_pyramid: array<f32>;

#ifdef HIZ_PHASE1
@group(0) @binding(3) var<storage, read_write> phase1_input: array<u32>;
@group(0) @binding(4) var<storage, read_write> phase2_input: array<atomic<u32>>;
#else
@group(0) @binding(3) var<storage, read_write> phase2_input: array<u32>;
#endif

fn sample_hiz_max(rect: vec4<f32>, mip: u32) -> f32 {
    let base = vec2<u32>(u32(hiz_params.viewport_size.x), u32(hiz_params.viewport_size.y));
    let offset = hiz_mip_offset(base, mip);
    let dims = hiz_mip_dims(base, mip);
    let max_x = dims.x - 1u;
    let max_y = dims.y - 1u;
    let base_max = base - vec2<u32>(1u);
    let px0 = clamp(vec2<u32>(floor(rect.xy * hiz_params.viewport_size)), vec2<u32>(0u), base_max);
    let px1 = clamp(vec2<u32>(floor(rect.zw * hiz_params.viewport_size)), vec2<u32>(0u), base_max);
    let x0 = min(px0.x >> mip, max_x);
    let y0 = min(px0.y >> mip, max_y);
    let x1 = min(px1.x >> mip, max_x);
    let y1 = min(px1.y >> mip, max_y);
    if (x1 - x0) > 3u || (y1 - y0) > 3u {
        return 1.0;
    }
    var max_depth = 0.0;
    for (var y = y0; y <= y1; y = y + 1u) {
        for (var x = x0; x <= x1; x = x + 1u) {
            max_depth = max(max_depth, hiz_pyramid[offset + y * dims.x + x]);
        }
    }
    return max_depth;
}

fn hiz_cull_sphere(center: vec3<f32>, radius: f32) -> bool {
    if radius <= 0.0 || hiz_params.hiz_mip_count == 0u {
        return false;
    }
    let rect = project_sphere_to_screen_rect(
        center,
        radius,
        hiz_params.view_proj,
        hiz_params.viewport_size,
    );
    let rect_size = rect.zw - rect.xy;
    if rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return false;
    }
    let mip = min(select_hiz_mip(rect, hiz_params.viewport_size), hiz_params.hiz_mip_count - 1u);
    let hiz_depth = sample_hiz_max(rect, mip);
    let nearest_depth = sphere_nearest_depth(center, radius, hiz_params.view_proj);
    return hiz_occlusion_test(nearest_depth, hiz_depth);
}

#ifdef HIZ_PHASE1
fn is_visible_phase1(visibility_index: u32) -> bool {
    if visibility_index == ALWAYS_VISIBLE {
        return true;
    }
    if visibility_index == CULLED_SENTINEL {
        return false;
    }
    let word = visibility_index >> 5u;
    if word >= hiz_params.visibility_word_count {
        return false;
    }
    let bit = visibility_index & 31u;
    return ((phase1_input[word] >> bit) & 1u) != 0u;
}

@compute @workgroup_size(64)
fn cs_hiz_phase1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx >= hiz_params.item_count {
        return;
    }
    let base = hiz_params.items_word_offset + idx * 4u;
    let table_slot = phase1_input[base];
    let batch_index = phase1_input[base + 1u];
    let visibility_index = phase1_input[base + 2u];
    let gi_override = phase1_input[base + 3u];

    if batch_index >= hiz_params.hiz_batch_limit {
        return;
    }
    if !is_visible_phase1(visibility_index) {
        return;
    }
    let inst = instance_table[table_slot];
    if !hiz_cull_sphere(inst.bounds_center, inst.bounds_radius) {
        return;
    }

    phase1_input[base + 2u] = CULLED_SENTINEL;
    if hiz_params.phase2_items_word_offset > 0u {
        let slot = atomicAdd(&phase2_input[0], 1u);
        if slot < hiz_params.item_count {
            let dst = hiz_params.phase2_items_word_offset + slot * 4u;
            atomicStore(&phase2_input[dst], table_slot);
            atomicStore(&phase2_input[dst + 1u], batch_index);
            atomicStore(&phase2_input[dst + 2u], ALWAYS_VISIBLE);
            atomicStore(&phase2_input[dst + 3u], gi_override);
        }
    }
}
#else
@compute @workgroup_size(64)
fn cs_hiz_phase2(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    let rejected_count = min(phase2_input[0], hiz_params.item_count);
    if slot >= rejected_count {
        return;
    }
    let base = hiz_params.phase2_items_word_offset + slot * 4u;
    let table_slot = phase2_input[base];
    let inst = instance_table[table_slot];
    if hiz_cull_sphere(inst.bounds_center, inst.bounds_radius) {
        phase2_input[base + 2u] = CULLED_SENTINEL;
    }
}
#endif

#else

const MAX_CULL_VIEWS: u32 = 8u;
const PLANES_PER_VIEW: u32 = 6u;
const MAX_CULL_PLANES: u32 = MAX_CULL_VIEWS * PLANES_PER_VIEW;

struct CompactParams {
    frustum_planes: array<vec4<f32>, MAX_CULL_PLANES>,
    culling_mask: u32,
    cull_mode: u32,
    item_count: u32,
    visibility_word_count: u32,
    items_word_offset: u32,
    view_count: u32,
    _pad1: u32,
    _pad2: u32,
};

struct DrawIndexedIndirectArgs {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

@group(0) @binding(0) var<uniform> params: CompactParams;
@group(0) @binding(1) var<storage, read> instance_table: array<InstanceData>;
@group(0) @binding(2) var<storage, read> compact_input: array<u32>;
@group(0) @binding(3) var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;
@group(0) @binding(4) var<storage, read_write> compacted_instances: array<InstanceData>;

const CULL_MODE_FRUSTUM_LAYER: u32 = 1u;
const CULL_MODE_FRUSTUM_UNION: u32 = 2u;
const CULL_MODE_PHASE2_LIST: u32 = 3u;

fn is_visible(visibility_index: u32) -> bool {
    if visibility_index == ALWAYS_VISIBLE {
        return true;
    }
    if visibility_index == CULLED_SENTINEL {
        return false;
    }
    let word = visibility_index >> 5u;
    if word >= params.visibility_word_count {
        return false;
    }
    let bit = visibility_index & 31u;
    return ((compact_input[word] >> bit) & 1u) != 0u;
}

fn sphere_outside_plane(center: vec3<f32>, radius: f32, plane: vec4<f32>) -> bool {
    return dot(plane.xyz, center) + plane.w < -radius;
}

fn sphere_in_view(center: vec3<f32>, radius: f32, view_idx: u32) -> bool {
    let plane_base = view_idx * PLANES_PER_VIEW;
    for (var i = 0u; i < PLANES_PER_VIEW; i = i + 1u) {
        if sphere_outside_plane(center, radius, params.frustum_planes[plane_base + i]) {
            return false;
        }
    }
    return true;
}

fn visible_in_any_view(center: vec3<f32>, radius: f32) -> bool {
    if params.view_count == 0u {
        return false;
    }
    // Non-positive radius marks uncullable or unset bounds (e.g. non-finite deformed poses).
    if radius <= 0.0 {
        return true;
    }
    let count = min(params.view_count, MAX_CULL_VIEWS);
    for (var v = 0u; v < count; v = v + 1u) {
        if sphere_in_view(center, radius, v) {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    let active_count = select(
        params.item_count,
        min(compact_input[0], params.item_count),
        params.cull_mode == CULL_MODE_PHASE2_LIST,
    );
    if idx >= active_count {
        return;
    }
    let base = params.items_word_offset + idx * 4u;
    let table_slot = compact_input[base];
    let batch_index = compact_input[base + 1u];
    let visibility_index = compact_input[base + 2u];
    let gi_override = compact_input[base + 3u];

    var inst = instance_table[table_slot];
    if params.cull_mode == CULL_MODE_FRUSTUM_LAYER {
        if (inst.layer_mask & params.culling_mask) == 0u {
            return;
        }
        if !visible_in_any_view(inst.bounds_center, inst.bounds_radius) {
            return;
        }
    } else if params.cull_mode == CULL_MODE_FRUSTUM_UNION {
        if !visible_in_any_view(inst.bounds_center, inst.bounds_radius) {
            return;
        }
    } else if params.cull_mode == CULL_MODE_PHASE2_LIST {
        if visibility_index == CULLED_SENTINEL {
            return;
        }
    } else if !is_visible(visibility_index) {
        return;
    }

    let local_idx = atomicAdd(&indirect_args[batch_index].instance_count, 1u);
    let batch_compact_offset = compact_input[params.visibility_word_count + batch_index];
    if gi_override != KEEP_GI {
        inst.gi_index = gi_override;
    }
    // Compacted records live at dense batch offsets, so carry the source
    // 1-based InstanceTable slot in `mesh_id` for vertex.wgsl -> gbuffer.wgsl.
    inst.mesh_id = table_slot + 1u;
    compacted_instances[batch_compact_offset + local_idx] = inst;
}

#endif
