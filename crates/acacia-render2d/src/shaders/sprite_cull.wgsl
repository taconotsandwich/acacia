// GPU sprite culling, key generation, compaction, instance packing and slice
// indirect-draw argument building (`gpu_table.rs`, `gpu_cull.rs`).
//
// Between `cs_cull` and `cs_pack`, `acacia-render`'s `KeyedSort` sorts
// `sort_entries` in place (4 key words + slot index, ascending).
//
// Every entry point binds at most four storage buffers per stage so the
// compute pipelines validate under the downlevel 4-storage-buffer limit.

#import "shaders/render/sort_key.wgsl"

const WORKGROUP_SIZE: u32 = 64u;
const SORT_ENTRY_WORDS: u32 = 5u;
const INSTANCE_WORDS: u32 = 12u;

const SORT_MODE_SHIFT: u32 = 25u;
const SORT_MODE_YSORT: u32 = 1u;
const SORT_MODE_ISO: u32 = 2u;
const ALPHA_STRAIGHT_BIT: u32 = 27u;
const FLAG_VISIBLE: u32 = 1u << 28u;
const FLAG_ATLAS_READY: u32 = 1u << 29u;
const FILTER_LINEAR_BIT: u32 = 30u;
const FLAG_IN_SORTING_GROUP: u32 = 1u << 31u;
const SORTING_GROUP_W1_TAG: u32 = 0xFEu;

// Must match `SpriteCullParams` in `gpu_table.rs`.
struct SpriteCullParams {
    viewport_min_x: f32,
    viewport_min_y: f32,
    viewport_max_x: f32,
    viewport_max_y: f32,

    iso_axis_x: f32,
    iso_axis_y: f32,
    cull_bounds: u32,
    culling_mask: u32,

    sprite_count: u32,
    sort_capacity: u32,
    slice_count: u32,
    use_first_instance: u32,
};

// Must match `GpuSpriteRecord` in `gpu_table.rs` (112 bytes, 28 scalars).
struct GpuSpriteRecord {
    r0_x: f32,
    r0_y: f32,
    r0_z: f32,
    layer_mask: u32,

    r1_x: f32,
    r1_y: f32,
    r1_z: f32,
    flags_atlas: u32,

    region_uv_lo: u32,
    region_uv_hi: u32,
    pivot_packed: u32,
    color_packed: u32,

    fill_packed: u32,
    sort_meta: u32,
    pivot_x: f32,
    pivot_y: f32,

    sort_pos_x: f32,
    sort_pos_y: f32,
    entity_gen: u32,
    entity_index: u32,

    prev_r0_x: f32,
    prev_r0_y: f32,
    prev_r0_z: f32,
    normal_index: u32,

    prev_r1_x: f32,
    prev_r1_y: f32,
    prev_r1_z: f32,
    prev_pivot_packed: u32,
};

// Matches wgpu / Vulkan `DrawIndexedIndirectArgs` (20 bytes).
struct DrawIndexedIndirectArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

@group(0) @binding(0) var<uniform> params: SpriteCullParams;
@group(0) @binding(1) var<storage, read_write> sort_entries: array<u32>;
@group(0) @binding(2) var<storage, read_write> counters: array<atomic<u32>>;

@group(1) @binding(0) var<storage, read> sprite_table: array<GpuSpriteRecord>;
@group(1) @binding(1) var<storage, read> slice_keys: array<vec4<u32>>;
@group(1) @binding(2) var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;

// First half `[0 .. sort_capacity * 12)` holds current `SpriteInstance`s;
// second half `[sort_capacity * 12 .. 2 * sort_capacity * 12)` holds previous-
// frame transforms for `world_sprite_motion`.
@group(2) @binding(0) var<storage, read_write> sorted_instances: array<u32>;
@group(2) @binding(1) var<storage, read_write> sorted_meta: array<u32>;

@compute @workgroup_size(64)
fn cs_clear(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i == 0u) {
        atomicStore(&counters[0], 0u);
    }
    if (i >= params.sort_capacity) {
        return;
    }
    let base = i * SORT_ENTRY_WORDS;
    sort_entries[base + 0u] = SORT_KEY_PADDING;
    sort_entries[base + 1u] = SORT_KEY_PADDING;
    sort_entries[base + 2u] = SORT_KEY_PADDING;
    sort_entries[base + 3u] = SORT_KEY_PADDING;
    sort_entries[base + 4u] = SORT_KEY_PADDING;
}

fn quad_intersects_viewport(rec: GpuSpriteRecord) -> bool {
    let px = rec.pivot_x;
    let py = rec.pivot_y;
    let lx0 = -px;
    let lx1 = 1.0 - px;
    let ly0 = -py;
    let ly1 = 1.0 - py;

    let c0x = rec.r0_x * lx0 + rec.r0_y * ly0 + rec.r0_z;
    let c0y = rec.r1_x * lx0 + rec.r1_y * ly0 + rec.r1_z;
    let c1x = rec.r0_x * lx1 + rec.r0_y * ly0 + rec.r0_z;
    let c1y = rec.r1_x * lx1 + rec.r1_y * ly0 + rec.r1_z;
    let c2x = rec.r0_x * lx0 + rec.r0_y * ly1 + rec.r0_z;
    let c2y = rec.r1_x * lx0 + rec.r1_y * ly1 + rec.r1_z;
    let c3x = rec.r0_x * lx1 + rec.r0_y * ly1 + rec.r0_z;
    let c3y = rec.r1_x * lx1 + rec.r1_y * ly1 + rec.r1_z;

    let min_x = min(min(c0x, c1x), min(c2x, c3x));
    let max_x = max(max(c0x, c1x), max(c2x, c3x));
    let min_y = min(min(c0y, c1y), min(c2y, c3y));
    let max_y = max(max(c0y, c1y), max(c2y, c3y));

    return min_x < params.viewport_max_x
        && max_x > params.viewport_min_x
        && min_y < params.viewport_max_y
        && max_y > params.viewport_min_y;
}

fn compute_sort_depth(rec: GpuSpriteRecord) -> f32 {
    let mode = (rec.sort_meta >> SORT_MODE_SHIFT) & 3u;
    if (mode == SORT_MODE_YSORT) {
        return -rec.sort_pos_y;
    }
    if (mode == SORT_MODE_ISO) {
        return -(rec.sort_pos_x * params.iso_axis_x + rec.sort_pos_y * params.iso_axis_y);
    }
    return 0.0;
}

@compute @workgroup_size(64)
fn cs_cull(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    if (slot >= params.sprite_count) {
        return;
    }
    let rec = sprite_table[slot];
    if (rec.layer_mask == 0u || (rec.layer_mask & params.culling_mask) == 0u) {
        return;
    }
    if ((rec.sort_meta & FLAG_VISIBLE) == 0u || (rec.sort_meta & FLAG_ATLAS_READY) == 0u) {
        return;
    }
    if (params.cull_bounds != 0u && !quad_intersects_viewport(rec)) {
        return;
    }

    let raw_depth = compute_sort_depth(rec);
    // Match `acacia_render::sort_key::depth_bits`: NaN maps to +0.0 and -0.0 to +0.0.
    let norm_depth = select(raw_depth + 0.0, 0.0, raw_depth != raw_depth);
    let depth_bits = sort_key_f32(norm_depth);

    let layer = rec.sort_meta & 0xFFu;
    let order_biased = (rec.sort_meta >> 8u) & 0xFFFFu;
    let translucent = (rec.sort_meta >> 24u) & 1u;
    let atlas_index = (rec.flags_atlas >> 8u) & 0x00FFFFFFu;

    let w0 = (layer << 24u) | (order_biased << 8u) | (depth_bits >> 24u);
    var w1: u32;
    var w2: u32;
    var w3: u32;
    if ((rec.sort_meta & FLAG_IN_SORTING_GROUP) != 0u) {
        w1 = ((depth_bits & 0x00FFFFFFu) << 8u) | SORTING_GROUP_W1_TAG;
        w2 = rec.entity_gen;
        w3 = rec.entity_index;
    } else {
        w1 = ((depth_bits & 0x00FFFFFFu) << 8u) | (translucent << 7u) | ((atlas_index >> 17u) & 0x7Fu);
        w2 = ((atlas_index & 0x1FFFFu) << 15u) | min(rec.entity_gen, 0x7FFFu);
        w3 = rec.entity_index;
    }

    let out_idx = atomicAdd(&counters[0], 1u);
    if (out_idx >= params.sort_capacity) {
        return;
    }
    let base = out_idx * SORT_ENTRY_WORDS;
    sort_entries[base + 0u] = w0;
    sort_entries[base + 1u] = w1;
    sort_entries[base + 2u] = w2;
    sort_entries[base + 3u] = w3;
    sort_entries[base + 4u] = slot;
}

@compute @workgroup_size(64)
fn cs_pack(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let visible = min(atomicLoad(&counters[0]), params.sort_capacity);
    if (i >= visible) {
        return;
    }
    let slot = sort_entries[i * SORT_ENTRY_WORDS + 4u];
    let rec = sprite_table[slot];
    let base = i * INSTANCE_WORDS;
    let prev_base = (params.sort_capacity + i) * INSTANCE_WORDS;

    sorted_instances[base + 0u] = bitcast<u32>(rec.r0_x);
    sorted_instances[base + 1u] = bitcast<u32>(rec.r0_y);
    sorted_instances[base + 2u] = bitcast<u32>(rec.r0_z);
    sorted_instances[base + 3u] = bitcast<u32>(rec.r1_x);
    sorted_instances[base + 4u] = bitcast<u32>(rec.r1_y);
    sorted_instances[base + 5u] = bitcast<u32>(rec.r1_z);
    sorted_instances[base + 6u] = rec.region_uv_lo;
    sorted_instances[base + 7u] = rec.region_uv_hi;
    sorted_instances[base + 8u] = rec.pivot_packed;
    sorted_instances[base + 9u] = rec.color_packed;
    sorted_instances[base + 10u] = rec.flags_atlas;
    sorted_instances[base + 11u] = rec.fill_packed;

    sorted_instances[prev_base + 0u] = bitcast<u32>(rec.prev_r0_x);
    sorted_instances[prev_base + 1u] = bitcast<u32>(rec.prev_r0_y);
    sorted_instances[prev_base + 2u] = bitcast<u32>(rec.prev_r0_z);
    sorted_instances[prev_base + 3u] = bitcast<u32>(rec.prev_r1_x);
    sorted_instances[prev_base + 4u] = bitcast<u32>(rec.prev_r1_y);
    sorted_instances[prev_base + 5u] = bitcast<u32>(rec.prev_r1_z);
    sorted_instances[prev_base + 6u] = 0u;
    sorted_instances[prev_base + 7u] = 0u;
    sorted_instances[prev_base + 8u] = rec.prev_pivot_packed;
    sorted_instances[prev_base + 9u] = 0u;
    sorted_instances[prev_base + 10u] = 0u;
    sorted_instances[prev_base + 11u] = 0u;
}

@compute @workgroup_size(64)
fn cs_pack_meta(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let visible = min(atomicLoad(&counters[0]), params.sort_capacity);
    if (i >= visible) {
        return;
    }
    let slot = sort_entries[i * SORT_ENTRY_WORDS + 4u];
    let rec = sprite_table[slot];
    let alpha_straight = (rec.sort_meta >> ALPHA_STRAIGHT_BIT) & 1u;
    let filter_linear = (rec.sort_meta >> FILTER_LINEAR_BIT) & 1u;
    sorted_meta[i] = (rec.normal_index & 0xFFFFu) | (alpha_straight << 16u) | (filter_linear << 17u);
}

// Whether sorted sprite entry `idx` sorts strictly before `boundary`
// (`boundary = [w0, w1, w2, w3]`).
fn entry_before_boundary(idx: u32, boundary: vec4<u32>) -> bool {
    let base = idx * SORT_ENTRY_WORDS;
    let w0 = sort_entries[base + 0u];
    if (w0 != boundary.x) {
        return w0 < boundary.x;
    }
    let w1 = sort_entries[base + 1u];
    if (w1 != boundary.y) {
        return w1 < boundary.y;
    }
    let w2 = sort_entries[base + 2u];
    if (w2 != boundary.z) {
        return w2 < boundary.z;
    }
    let w3 = sort_entries[base + 3u];
    return w3 < boundary.w;
}

fn lower_bound(count: u32, boundary: vec4<u32>) -> u32 {
    var lo = 0u;
    var hi = count;
    while (lo < hi) {
        let mid = lo + ((hi - lo) >> 1u);
        if (entry_before_boundary(mid, boundary)) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

@compute @workgroup_size(64)
fn cs_build_slices(@builtin(global_invocation_id) gid: vec3<u32>) {
    let s = gid.x;
    if (s >= params.slice_count) {
        return;
    }
    let visible = min(atomicLoad(&counters[0]), params.sort_capacity);
    var start = 0u;
    if (s > 0u) {
        start = lower_bound(visible, slice_keys[s - 1u]);
    }
    var end = visible;
    if (s + 1u < params.slice_count) {
        end = lower_bound(visible, slice_keys[s]);
    }
    let count = select(0u, end - start, end > start);
    let first = select(0u, start, params.use_first_instance != 0u);
    indirect_args[s] = DrawIndexedIndirectArgs(6u, count, 0u, 0, first);
}
