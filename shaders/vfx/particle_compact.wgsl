// GPU particle compaction kernels.
//
// After every simulation step, `cs_reset` (one thread) then `cs_main` (one
// thread per slot) rebuild the step's two lists from the particle flags:
//
//   alive_indices: the live slots; their count is the indirect draw's
//                  `instance_count`, so the draw never needs a CPU readback.
//   dead_indices:  the free slots the next step's spawn takes, after the
//                  two-word header [free count, particles spawned so far].
//
// `cs_clear` empties an emitter (every slot free, nothing drawn). It runs when
// the emitter is cleared, restarted or freshly allocated, before any step.
//
// Four storage buffers, the downlevel `maxStorageBuffersPerShaderStage`
// limit: particles, alive_indices, dead_indices, indirect_args.
//
// DrawIndexedIndirect args (u32 indices):
//   [0] index_count  [1] instance_count  [2] first_index
//   [3] base_vertex  [4] first_instance

#import "particle_common.wgsl"

@group(0) @binding(0) var<uniform> step: GpuStep;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> alive_indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> dead_indices: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> indirect_args: array<atomic<u32>, 5>;

// Zero the alive and free counts before `cs_main` appends to them, and set the
// draw's fixed fields (`step.misc.w` indices per particle). The spawn counter
// at dead_indices[1] is kept.
@compute @workgroup_size(1)
fn cs_reset() {
    atomicStore(&indirect_args[0], step.misc.w);
    atomicStore(&indirect_args[1], 0u);
    atomicStore(&indirect_args[2], 0u);
    atomicStore(&indirect_args[3], 0u);
    atomicStore(&indirect_args[4], 0u);
    atomicStore(&dead_indices[0], 0u);
}

// Append each slot to the alive list or the free list. One thread per slot
// over [0, capacity), so each list holds at most `capacity` entries.
@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    let capacity = step.spawn.x;
    if (slot >= capacity) {
        return;
    }
    if ((particles[slot].flags & PARTICLE_ALIVE) != 0u) {
        let at = atomicAdd(&indirect_args[1], 1u);
        if (at < capacity) {
            alive_indices[at] = slot;
        }
    } else {
        let at = atomicAdd(&dead_indices[0], 1u);
        if (at < capacity) {
            atomicStore(&dead_indices[DEAD_LIST_BASE + at], slot);
        }
    }
}

// Kill every particle: each slot dead and free, nothing drawn, the spawn
// counter back at zero. One thread per slot.
@compute @workgroup_size(64)
fn cs_clear(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    let capacity = step.spawn.x;
    if (slot >= capacity) {
        return;
    }
    particles[slot].flags = 0u;
    atomicStore(&dead_indices[DEAD_LIST_BASE + slot], slot);
    if (slot == 0u) {
        atomicStore(&dead_indices[0], capacity);
        atomicStore(&dead_indices[1], 0u);
        atomicStore(&indirect_args[0], step.misc.w);
        atomicStore(&indirect_args[1], 0u);
        atomicStore(&indirect_args[2], 0u);
        atomicStore(&indirect_args[3], 0u);
        atomicStore(&indirect_args[4], 0u);
    }
}
