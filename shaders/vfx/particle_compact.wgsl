// GPU particle compaction kernel (Phase 2).
//
// HARDWARE-VALIDATED: the production registry composes both entry points and
// builds them on a real four-storage-buffer device in
// `crates/acacia-gpu-test-support/tests/downlevel_storage_buffers.rs`. That
// checks pipeline shape, not the stronger live-particle result. The base WGSL
// is also validated by the naga parse test (no device needed).
//
// One thread per particle slot. Implements the spec §10 atomic-append pattern,
// folding the alive counter directly into the indirect draw args so the pass
// fits the downlevel `maxStorageBuffersPerShaderStage = 4` limit (particles,
// alive_indices, dead_indices, indirect_args — no separate alive_count buffer):
//   1. Alive particles atomically increment `indirect_args.instance_count`
//      (field index 1) — this IS the alive count — and write their slot index
//      into the compacted `alive_indices` list (the indirect draw reads this
//      list; instance N pulls alive_indices[N]).
//   2. Dead slots atomically push their index onto the `dead_indices` free-list
//      for reuse by next frame's spawn kernel.
//
// Free-list protocol (shared with particle_spawn.wgsl):
//   dead_indices[0]     = atomic free-slot count
//   dead_indices[1 + k] = a free particle slot index
//
// DrawIndexedIndirect args layout (indices into the u32 array):
//   [0] index_count  [1] instance_count  [2] first_index
//   [3] base_vertex  [4] first_instance
//
// Pass ordering (recorded by render_gpu.rs):
//   cs_reset (1 thread)  -> zero instance_count + set the fixed draw fields
//   cs_main  (per slot)  -> atomic-append alive/dead, incrementing instance_count

#import "particle_common.wgsl"

@group(0) @binding(0) var<uniform> params: SimParams;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> alive_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> dead_indices: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> indirect_args: array<atomic<u32>, 5>;

// Single-thread pass: reset the per-frame counters before the per-slot append.
// Zeroes `instance_count` (the atomic alive counter that `cs_main` increments)
// and writes the fixed DrawIndexedIndirect fields (6 indices per quad). Also
// zeroes the dead free-list count `dead_indices[0]` so `cs_main` REBUILDS the
// free list from scratch this frame (each of the `capacity` slots is visited
// exactly once below, so the rebuilt count is bounded by `capacity` and holds no
// stale/duplicate slots). The dispatch order is spawn -> sim -> cs_reset ->
// cs_main: this frame's spawn has already popped the list that LAST frame's
// cs_main built, so it is safe to clear the count here before rebuilding. Must be
// dispatched as one workgroup of one thread *before* `cs_main`.
@compute @workgroup_size(1)
fn cs_reset() {
    atomicStore(&indirect_args[0], 6u);  // index_count (quad = 2 tris)
    atomicStore(&indirect_args[1], 0u);  // instance_count (alive count, reset)
    atomicStore(&indirect_args[2], 0u);  // first_index
    atomicStore(&indirect_args[3], 0u);  // base_vertex
    atomicStore(&indirect_args[4], 0u);  // first_instance
    atomicStore(&dead_indices[0], 0u);   // free-list count (rebuilt by cs_main)
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.capacity) {
        return;
    }

    let alive = (particles[idx].flags & PARTICLE_ALIVE) != 0u;
    if (alive) {
        // Append this slot to the compacted alive list. The indirect draw's
        // instance_count IS the alive count, so increment it directly.
        //
        // The dispatch is exactly one thread per slot over [0, capacity) (the
        // `idx >= capacity` guard above + `dispatch_size(capacity, 64)` groups),
        // so each slot increments at most once and at most `capacity` slots are
        // alive. Thus `instance_count <= capacity` inherently and every `dst`
        // here is `< capacity` — the bounds check can never drop a live slot, so
        // the counter and the `alive_indices` write stay consistent (no slot is
        // counted without being written). This structurally prevents W4.
        let dst = atomicAdd(&indirect_args[1], 1u);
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
