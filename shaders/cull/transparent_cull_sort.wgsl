// cull/transparent_cull_sort.wgsl - Per-view GPU frustum + layer culling,
// sort-key generation, indirect argument emission, and InstanceData compaction
// for transparent draws.
//
// Pass 1 (`cs_cull_and_keys`, followed by `acacia_render::keyed_sort` over
// `sort_entries`) reads bounds, layer masks, and transforms from
// `InstanceTable`, culls every candidate against the active view frustum and
// culling mask, computes squared-distance-descending keys broken by entity
// index (and candidate index in `KeyedSort`), and pads culled or excess slots
// with `SORT_KEY_PADDING`.
//
// Pass 2 (`COMPACT_READ` for modes 0..2; `cs_write_indirect_multi_group` then
// `COMPACT_READ` `cs_compact_multi_group` for mode 3) writes IndirectDrawArgs
// and compacts surviving `InstanceData` records (with baked GI overrides
// applied) in back-to-front draw order. Every compute entry point binds at most
// 4 storage buffers to fit within `downlevel_defaults`.

#import "../common/instance.wgsl"
#import "../render/sort_key.wgsl"

const CANDIDATE_WORDS: u32 = 8u;
const GROUP_WORDS: u32 = 8u;
const KEEP_GI: u32 = 0xFFFFFFFFu;

const MODE_SINGLE_UNIFORM: u32 = 0u;
const MODE_SINGLE_MULTI_MESH: u32 = 1u;
const MODE_INTERLEAVED: u32 = 2u;
const MODE_GROUPED: u32 = 3u;

struct TransparentCullParams {
    frustum_planes: array<vec4<f32>, 6>,
    camera_position: vec4<f32>,
    culling_mask: u32,
    candidate_count: u32,
    padded_count: u32,
    group_count: u32,
    groups_word_offset: u32,
    compact_stride: u32,
    indirect_first_instance: u32,
    mode: u32,
};

struct SortMeta {
    surviving_count: atomic<u32>,
};

struct SortMetaRead {
    surviving_count: u32,
};

@group(0) @binding(0) var<uniform> params: TransparentCullParams;
@group(0) @binding(1) var<storage, read> instances: array<InstanceData>;
@group(0) @binding(2) var<storage, read> packed_input: array<u32>;
#ifdef COMPACT_READ
@group(0) @binding(3) var<storage, read> sort_entries: array<u32>;
@group(0) @binding(4) var<storage, read> sort_meta: SortMetaRead;
#else
@group(0) @binding(3) var<storage, read_write> sort_entries: array<u32>;
@group(0) @binding(4) var<storage, read_write> sort_meta: SortMeta;
#endif
@group(0) @binding(5) var<storage, read_write> indirect_args: array<u32>;
@group(0) @binding(6) var<storage, read_write> compacted_instances: array<InstanceData>;

fn has_finite_positive_radius(radius: f32) -> bool {
    let bits = bitcast<u32>(radius);
    return bits > 0u && bits < 0x7f800000u;
}

fn frustum_cull(center: vec3<f32>, radius: f32) -> bool {
    for (var i = 0u; i < 6u; i = i + 1u) {
        let plane = params.frustum_planes[i];
        if (dot(plane.xyz, center) + plane.w) < -radius {
            return true;
        }
    }
    return false;
}

fn cand_slot(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 0u];
}

fn cand_group_id(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 1u];
}

fn cand_layer_order(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 2u];
}

fn cand_entity_index(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 3u];
}

fn cand_gi_override(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 4u];
}

fn cand_index_count(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 5u];
}

fn cand_first_index(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 6u];
}

fn cand_base_vertex(cand_idx: u32) -> u32 {
    return packed_input[cand_idx * CANDIDATE_WORDS + 7u];
}

fn group_compact_offset(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 0u];
}

fn group_indirect_offset(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 1u];
}

fn group_uniform_mesh(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 2u];
}

fn group_compact_stride(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 3u];
}

fn group_capacity(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 4u];
}

fn group_index_count(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 5u];
}

fn group_first_index(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 6u];
}

fn group_base_vertex(group_id: u32) -> u32 {
    return packed_input[params.groups_word_offset + group_id * GROUP_WORDS + 7u];
}

fn write_indirect(
    arg_index: u32,
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: u32,
    first_instance: u32,
) {
    let base = arg_index * 5u;
    indirect_args[base + 0u] = index_count;
    indirect_args[base + 1u] = instance_count;
    indirect_args[base + 2u] = first_index;
    indirect_args[base + 3u] = base_vertex;
    indirect_args[base + 4u] = first_instance;
}

#ifdef COMPACT_READ

fn copy_compacted_instance(cand_idx: u32, dst_slot: u32) {
    let src_slot = cand_slot(cand_idx);
    var inst = instances[src_slot];
    let gi_override = cand_gi_override(cand_idx);
    if (gi_override != KEEP_GI) {
        inst.gi_index = gi_override;
    }
    compacted_instances[dst_slot] = inst;
}

@compute @workgroup_size(1)
fn cs_write_single_indirect() {
    write_indirect(
        0u,
        group_index_count(0u),
        sort_meta.surviving_count,
        group_first_index(0u),
        group_base_vertex(0u),
        0u,
    );
}

@compute @workgroup_size(64)
fn cs_write_indirect_multi_mesh(@builtin(global_invocation_id) gid: vec3<u32>) {
    let r = gid.x;
    if (r >= params.candidate_count) {
        return;
    }
    let entry_base = r * 4u;
    if (sort_entries[entry_base + 0u] == SORT_KEY_PADDING) {
        write_indirect(r, 0u, 0u, 0u, 0u, 0u);
        return;
    }
    let cand_idx = sort_entries[entry_base + 3u];
    let dst_slot = r * params.compact_stride;
    let first_inst = select(0u, dst_slot, params.indirect_first_instance != 0u);
    write_indirect(
        r,
        cand_index_count(cand_idx),
        1u,
        cand_first_index(cand_idx),
        cand_base_vertex(cand_idx),
        first_inst,
    );
}

@compute @workgroup_size(64)
fn cs_write_indirect_interleaved(@builtin(global_invocation_id) gid: vec3<u32>) {
    let r = gid.x;
    if (r >= params.candidate_count) {
        return;
    }
    let entry_base = r * 4u;
    let live = sort_entries[entry_base + 0u] != SORT_KEY_PADDING;
    let cand_idx = sort_entries[entry_base + 3u];
    let dst_slot = r * params.compact_stride;
    let first_inst = select(0u, dst_slot, params.indirect_first_instance != 0u);

    for (var g: u32 = 0u; g < params.group_count; g = g + 1u) {
        let arg_idx = r * params.group_count + g;
        if (live && cand_group_id(cand_idx) == g) {
            write_indirect(
                arg_idx,
                cand_index_count(cand_idx),
                1u,
                cand_first_index(cand_idx),
                cand_base_vertex(cand_idx),
                first_inst,
            );
        } else {
            write_indirect(arg_idx, 0u, 0u, 0u, 0u, 0u);
        }
    }
}

@compute @workgroup_size(64)
fn cs_compact_single(@builtin(global_invocation_id) gid: vec3<u32>) {
    let r = gid.x;
    if (r >= params.candidate_count) {
        return;
    }
    let entry_base = r * 4u;
    if (sort_entries[entry_base + 0u] == SORT_KEY_PADDING) {
        return;
    }
    let cand_idx = sort_entries[entry_base + 3u];
    let dst_slot = r * params.compact_stride;
    copy_compacted_instance(cand_idx, dst_slot);
}

@compute @workgroup_size(64)
fn cs_compact_multi_group(@builtin(global_invocation_id) gid: vec3<u32>) {
    let r = gid.x;
    if (r >= params.candidate_count) {
        return;
    }
    let entry_base = r * 4u;
    if (sort_entries[entry_base + 0u] == SORT_KEY_PADDING) {
        return;
    }
    let dst_slot = sort_entries[entry_base + 2u];
    let cand_idx = sort_entries[entry_base + 3u];
    copy_compacted_instance(cand_idx, dst_slot);
}

#else

@compute @workgroup_size(64)
fn cs_cull_and_keys(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= params.padded_count) {
        return;
    }
    let entry_base = i * 4u;
    if (i >= params.candidate_count) {
        sort_entries[entry_base + 0u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 1u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 2u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 3u] = SORT_KEY_PADDING;
        return;
    }

    let slot = cand_slot(i);
    let inst = instances[slot];
    let layer_visible = (inst.layer_mask & params.culling_mask) != 0u;
    let frustum_culled = has_finite_positive_radius(inst.bounds_radius)
        && frustum_cull(inst.bounds_center, inst.bounds_radius);
    if (!layer_visible || frustum_culled) {
        sort_entries[entry_base + 0u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 1u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 2u] = SORT_KEY_PADDING;
        sort_entries[entry_base + 3u] = SORT_KEY_PADDING;
        return;
    }

    atomicAdd(&sort_meta.surviving_count, 1u);
    let world_pos = inst.model_matrix[3].xyz;
    let delta = world_pos - params.camera_position.xyz;
    let dist_sq = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
    sort_entries[entry_base + 0u] = cand_layer_order(i);
    sort_entries[entry_base + 1u] = ~sort_key_f32(dist_sq);
    sort_entries[entry_base + 2u] = cand_entity_index(i);
    sort_entries[entry_base + 3u] = i;
}

// One thread per group scans the sorted entries in rank order so surviving
// records within every group keep their exact sorted order and receive dense
// destinations into that group's segment of `compacted_instances`.
@compute @workgroup_size(64)
fn cs_write_indirect_multi_group(@builtin(global_invocation_id) gid: vec3<u32>) {
    let g = gid.x;
    if (g >= params.group_count) {
        return;
    }

    let compact_base = group_compact_offset(g);
    let indirect_base = group_indirect_offset(g);
    let uniform_mesh = group_uniform_mesh(g);
    let stride = group_compact_stride(g);
    let capacity = group_capacity(g);

    var local_idx: u32 = 0u;
    for (var r: u32 = 0u; r < params.candidate_count; r = r + 1u) {
        let entry_base = r * 4u;
        if (sort_entries[entry_base + 0u] == SORT_KEY_PADDING) {
            break;
        }
        let cand_idx = sort_entries[entry_base + 3u];
        if (cand_group_id(cand_idx) == g) {
            let dst_slot = compact_base + local_idx * stride;
            sort_entries[entry_base + 2u] = dst_slot;
            if (uniform_mesh == 0u) {
                let first_inst = select(0u, dst_slot, params.indirect_first_instance != 0u);
                write_indirect(
                    indirect_base + local_idx,
                    cand_index_count(cand_idx),
                    1u,
                    cand_first_index(cand_idx),
                    cand_base_vertex(cand_idx),
                    first_inst,
                );
            }
            local_idx = local_idx + 1u;
        }
    }

    if (uniform_mesh != 0u) {
        let first_inst = select(0u, compact_base, params.indirect_first_instance != 0u);
        write_indirect(
            indirect_base,
            group_index_count(g),
            local_idx,
            group_first_index(g),
            group_base_vertex(g),
            first_inst,
        );
    } else {
        for (var tail: u32 = local_idx; tail < capacity; tail = tail + 1u) {
            write_indirect(indirect_base + tail, 0u, 0u, 0u, 0u, 0u);
        }
    }
}

#endif
