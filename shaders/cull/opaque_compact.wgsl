// cull/opaque_compact.wgsl - Compact visible instances into batch slices
//
// Reads InstanceData from InstanceTable, filters by:
// - cull_mode == 0: main-view VisibilityBitset3D bits packed at the head of `compact_input`
// - cull_mode == 1: extra camera / probe capture frustum and `culling_mask`
// - cull_mode == 2: shadow view frustum union across `view_count` views (1..=8)
// increments each batch's `DrawIndexedIndirectArgs.instance_count`, and writes
// surviving InstanceData (with baked GI overrides applied) into
// `compacted_instances`.
//
// Bindings stay at 4 storage buffers + 1 uniform to fit downlevel_defaults.

#import "../common/instance.wgsl"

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

const ALWAYS_VISIBLE: u32 = 0xFFFFFFFFu;
const KEEP_GI: u32 = 0xFFFFFFFFu;
const CULL_MODE_FRUSTUM_LAYER: u32 = 1u;
const CULL_MODE_FRUSTUM_UNION: u32 = 2u;

fn is_visible(visibility_index: u32) -> bool {
    if visibility_index == ALWAYS_VISIBLE {
        return true;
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
    if idx >= params.item_count {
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
    } else if !is_visible(visibility_index) {
        return;
    }

    let local_idx = atomicAdd(&indirect_args[batch_index].instance_count, 1u);
    let batch_compact_offset = compact_input[params.visibility_word_count + batch_index];
    if gi_override != KEEP_GI {
        inst.gi_index = gi_override;
    }
    compacted_instances[batch_compact_offset + local_idx] = inst;
}
