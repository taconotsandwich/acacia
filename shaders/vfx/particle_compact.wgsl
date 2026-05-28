// GPU particle compaction kernel (Phase 2).
//
// COMPILE-VERIFIED ONLY (no GPU in CI; validated via the naga parse test).
//
// One thread per particle slot. Implements the spec §10 atomic-append pattern:
//   1. Alive particles atomically increment `alive_count` and write their slot
//      index into the compacted `alive_indices` list (the indirect draw reads
//      this list; instance N pulls alive_indices[N]).
//   2. Dead slots atomically push their index onto the `dead_indices` free-list
//      for reuse by next frame's spawn kernel.
//   3. The final alive count is mirrored into indirect_args.instance_count via
//      a single-thread write (thread 0).
//
// Free-list protocol (shared with particle_spawn.wgsl):
//   dead_indices[0]     = atomic free-slot count
//   dead_indices[1 + k] = a free particle slot index
//
// DrawIndexedIndirect args layout (indices into the u32 array):
//   [0] index_count  [1] instance_count  [2] first_index
//   [3] base_vertex  [4] first_instance

#import "particle_common.wgsl"

@group(0) @binding(0) var<uniform> params: SimParams;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> alive_count: atomic<u32>;
@group(0) @binding(3) var<storage, read_write> alive_indices: array<u32>;
@group(0) @binding(4) var<storage, read_write> dead_indices: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> indirect_args: array<atomic<u32>, 5>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.capacity) {
        return;
    }

    let alive = (particles[idx].flags & PARTICLE_ALIVE) != 0u;
    if (alive) {
        // Append this slot to the compacted alive list.
        let dst = atomicAdd(&alive_count, 1u);
        if (dst < params.capacity) {
            alive_indices[dst] = idx;
        }
    } else {
        // Push this slot onto the dead free-list stack (count++ then store).
        let pos = atomicAdd(&dead_indices[0], 1u);
        if (pos + 1u <= params.capacity) {
            atomicStore(&dead_indices[pos + 1u], idx);
        }
    }
}

// Single-thread pass: copy the compacted alive count into the indirect draw
// args' instance_count slot, and set the fixed index_count (6 indices per quad).
// Dispatched with one workgroup of one thread after `cs_main` completes.
@compute @workgroup_size(1)
fn cs_finalize() {
    atomicStore(&indirect_args[0], 6u);            // index_count (quad = 2 tris)
    atomicStore(&indirect_args[1], atomicLoad(&alive_count)); // instance_count
    atomicStore(&indirect_args[2], 0u);            // first_index
    atomicStore(&indirect_args[3], 0u);            // base_vertex
    atomicStore(&indirect_args[4], 0u);            // first_instance
}
