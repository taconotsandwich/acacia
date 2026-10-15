// GPU particle draw-order sort.
//
// Sorts an emitter's compacted alive list into the effect's `SortMode` order
// (`render/view.rs` `particle_draw_order`) with a bitonic sort over
// `count` = the next power of two of the emitter's capacity:
//
//   cs_keys   one (key, slot) pair per entry; entries past the alive count
//             get the largest key so they sort to the end
//   cs_step   one compare-and-swap pass of the bitonic network, `(j, k)`
//             from the uniform (one dispatch per pass, dynamic offset)
//   cs_write  the sorted slots back into `alive_indices`
//
// Keys sort ascending as unsigned integers; descending orders invert them.
// Ties fall back to the slot index, so the order is the same every frame.
//
// Four storage buffers: particles, alive_indices, keys, indirect_args.

#import "particle_common.wgsl"

// Must match `GpuSortStep` in `gpu/program.rs`.
struct SortStep {
    // x = j, y = k, z = count (a power of two), w = SORT_* mode
    pass_info: vec4<u32>,
    // xyz = camera world position
    camera: vec4<f32>,
    // xyz = emitter world position, w = 1 for particles stored in its frame
    emitter_position: vec4<f32>,
    emitter_rotation: vec4<f32>,
};

const SORT_BY_DISTANCE: u32 = 0u;
const SORT_OLDEST_FIRST: u32 = 1u;
const SORT_YOUNGEST_FIRST: u32 = 2u;

@group(0) @binding(0) var<uniform> sort: SortStep;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> alive_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> keys: array<vec2<u32>>;
@group(0) @binding(4) var<storage, read> indirect_args: array<u32, 5>;

// A float as an unsigned integer with the same order (`f32::total_cmp`).
fn ordered_bits(value: f32) -> u32 {
    let bits = bitcast<u32>(value);
    if ((bits & 0x80000000u) != 0u) {
        return ~bits;
    }
    return bits | 0x80000000u;
}

fn sort_key(slot: u32) -> u32 {
    let p = particles[slot];
    switch (sort.pass_info.w) {
        case SORT_BY_DISTANCE: {
            // Farthest first.
            var position = p.position;
            if (sort.emitter_position.w > 0.5) {
                position = quat_rotate(sort.emitter_rotation, position)
                    + sort.emitter_position.xyz;
            }
            let d = position - sort.camera.xyz;
            return ~ordered_bits(dot(d, d));
        }
        case SORT_OLDEST_FIRST: {
            return ~ordered_bits(p.age);
        }
        default: {
            return ordered_bits(p.age);
        }
    }
}

@compute @workgroup_size(64)
fn cs_keys(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= sort.pass_info.z) {
        return;
    }
    if (i < indirect_args[1]) {
        let slot = alive_indices[i];
        keys[i] = vec2<u32>(sort_key(slot), slot);
    } else {
        keys[i] = vec2<u32>(0xffffffffu, 0xffffffffu);
    }
}

fn before(a: vec2<u32>, b: vec2<u32>) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

@compute @workgroup_size(64)
fn cs_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let j = sort.pass_info.x;
    let k = sort.pass_info.y;
    if (i >= sort.pass_info.z) {
        return;
    }
    let partner = i ^ j;
    if (partner <= i) {
        return;
    }
    let a = keys[i];
    let b = keys[partner];
    let ascending = (i & k) == 0u;
    if (before(b, a) == ascending) {
        keys[i] = b;
        keys[partner] = a;
    }
}

@compute @workgroup_size(64)
fn cs_write(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= sort.pass_info.z || i >= indirect_args[1]) {
        return;
    }
    alive_indices[i] = keys[i].y;
}
