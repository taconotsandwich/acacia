// GPU particle draw-order sort.
//
// Sorts an emitter's compacted alive list into the effect's `SortMode` order
// (`render/view.rs` `particle_draw_order`) with the shared keyed sort
// (`render/keyed_sort.wgsl`) over `count` = the next power of two of the
// emitter's capacity:
//
//   cs_keys   one (key, slot) entry per alive particle; entries past the
//             alive count are padding so they sort to the end
//   cs_write  the sorted slots back into `alive_indices`
//
// The keyed sort's passes run between the two. Keys sort ascending as
// unsigned integers; descending orders invert them. Ties fall back to the
// slot index, so the order is the same every frame.
//
// Four storage buffers: particles, alive_indices, keys, indirect_args.

#import "particle_common.wgsl"
#import "../render/sort_key.wgsl"

// Must match `GpuSortKeys` in `gpu/program.rs`.
struct SortKeys {
    // x = count (a power of two), y = SORT_* mode
    info: vec4<u32>,
    // xyz = camera world position
    camera: vec4<f32>,
    // xyz = emitter world position, w = 1 for particles stored in its frame
    emitter_position: vec4<f32>,
    emitter_rotation: vec4<f32>,
};

const SORT_BY_DISTANCE: u32 = 0u;
const SORT_OLDEST_FIRST: u32 = 1u;
const SORT_YOUNGEST_FIRST: u32 = 2u;

@group(0) @binding(0) var<uniform> sort: SortKeys;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> alive_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> keys: array<vec2<u32>>;
@group(0) @binding(4) var<storage, read> indirect_args: array<u32, 5>;

fn sort_key(slot: u32) -> u32 {
    let p = particles[slot];
    switch (sort.info.y) {
        case SORT_BY_DISTANCE: {
            // Farthest first.
            var position = p.position;
            if (sort.emitter_position.w > 0.5) {
                position = quat_rotate(sort.emitter_rotation, position)
                    + sort.emitter_position.xyz;
            }
            let d = position - sort.camera.xyz;
            return ~sort_key_f32(dot(d, d));
        }
        case SORT_OLDEST_FIRST: {
            return ~sort_key_f32(p.age);
        }
        default: {
            return sort_key_f32(p.age);
        }
    }
}

@compute @workgroup_size(64)
fn cs_keys(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= sort.info.x) {
        return;
    }
    if (i < indirect_args[1]) {
        let slot = alive_indices[i];
        keys[i] = vec2<u32>(sort_key(slot), slot);
    } else {
        keys[i] = vec2<u32>(SORT_KEY_PADDING, SORT_KEY_PADDING);
    }
}

@compute @workgroup_size(64)
fn cs_write(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= sort.info.x || i >= indirect_args[1]) {
        return;
    }
    alive_indices[i] = keys[i].y;
}
