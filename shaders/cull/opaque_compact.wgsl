// cull/opaque_compact.wgsl - Compact visible opaque instances into batch slices
//
// Reads InstanceData from InstanceTable, checks main-view VisibilityBitset3D
// bits packed into the header of `compact_input`, increments each batch's
// `DrawIndexedIndirectArgs.instance_count`, and writes surviving InstanceData
// (with baked GI overrides applied) into `compacted_instances`.
//
// Bindings stay at 4 storage buffers + 1 uniform to fit downlevel_defaults.

#import "../common/instance.wgsl"

struct CompactParams {
    item_count: u32,
    visibility_word_count: u32,
    items_word_offset: u32,
    _pad: u32,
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

    if !is_visible(visibility_index) {
        return;
    }

    let local_idx = atomicAdd(&indirect_args[batch_index].instance_count, 1u);
    let batch_compact_offset = compact_input[params.visibility_word_count + batch_index];
    var inst = instance_table[table_slot];
    if gi_override != KEEP_GI {
        inst.gi_index = gi_override;
    }
    compacted_instances[batch_compact_offset + local_idx] = inst;
}
