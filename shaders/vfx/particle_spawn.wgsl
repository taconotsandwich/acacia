// GPU particle spawn kernel (Phase 2).
//
// COMPILE-VERIFIED ONLY (no GPU in CI; validated via the naga parse test).
//
// One thread per particle to spawn this frame. The CPU computes `spawn_count`
// (continuous-rate accumulator + bursts + scripted emits, clamped to free slots
// and the budget) and uploads it in `SimParams`; this kernel pulls free slots
// off the `dead_indices` free-list and initializes them from the spawn params.
//
// Free-list protocol (shared with particle_compact.wgsl):
//   dead_indices[0]      = atomic free-slot count (how many indices follow)
//   dead_indices[1 + k]  = a free particle slot index
// A spawn thread atomically decrements the count to claim the slot on top of
// the stack. If the stack is empty (count underflows), the thread does nothing.

#import "particle_common.wgsl"

@group(0) @binding(0) var<uniform> params: SimParams;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> dead_indices: array<atomic<u32>>;

fn rand_range(seed: u32, lo: f32, hi: f32) -> f32 {
    return lo + (hi - lo) * rand_unit(hash_u32(seed));
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= params.spawn_count) {
        return;
    }

    // Claim a free slot off the top of the dead-index stack. The free count is
    // at dead_indices[0]; the stack entries are at [1 ..= count], so a valid pop
    // returns an old count `prev` in [1, capacity] and the claimed slot lives at
    // dead_indices[prev].
    //
    // `atomicSub` returns the value BEFORE the subtract. When more spawn threads
    // run than there are free slots, the extra threads see `prev == 0u` or, once
    // the counter wraps past zero under the concurrent race, a huge `prev`
    // (~u32::MAX). Treat BOTH as a failed pop: there is no slot, so restore the
    // count and bail WITHOUT touching `dead_indices[prev]` (which would be a
    // wild out-of-bounds read) and WITHOUT writing a particle. Only `prev` in
    // [1, capacity] indexes a real free slot. This makes over-pop safe even under
    // the race (W2/C).
    let prev = atomicSub(&dead_indices[0], 1u);
    if (prev == 0u || prev > params.capacity) {
        // Stack was empty (or wrapped); undo and bail (no slot to spawn into).
        atomicAdd(&dead_indices[0], 1u);
        return;
    }
    let slot = atomicLoad(&dead_indices[prev]);
    if (slot >= params.capacity) {
        return;
    }

    // Deterministic per-particle seed from the emitter base seed + thread index.
    let seed = hash_u32(params.spawn_base_seed ^ (i * 0x9e3779b9u));

    let r = params.speed_lifetime_range;
    let speed = rand_range(seed ^ 0x1234u, r.x, r.y);
    let lifetime = rand_range(seed ^ 0x5678u, r.z, r.w);

    // Spawn direction: a hash-jittered unit-ish vector (the full CPU shape
    // sampler is not ported to the GPU in this commit — documented seam). Point
    // emitters dominate; richer shapes are a follow-up.
    let dx = rand_unit(hash_u32(seed ^ 0x0au)) * 2.0 - 1.0;
    let dy = rand_unit(hash_u32(seed ^ 0x0bu)) * 2.0 - 1.0;
    let dz = rand_unit(hash_u32(seed ^ 0x0cu)) * 2.0 - 1.0;
    let dir = normalize(vec3<f32>(dx, dy, dz) + vec3<f32>(0.0, 1.0, 0.0) * 1.0e-4);

    var p: Particle;
    p.position = params.emitter_position;
    p.age = 0.0;
    // Initial inherited velocity, folded in once at spawn (InheritMode::Initial).
    // `inherit_initial_factor` is 0.0 unless an `Initial` modifier is present, so
    // with no modifier the particle inherits no emitter velocity (CPU parity).
    p.velocity = dir * speed + params.emitter_velocity * params.inherit_initial_factor;
    p.lifetime = lifetime;
    p.color = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    p.size = 1.0;
    p.rotation = 0.0;
    p.seed = seed;
    p.flags = PARTICLE_ALIVE;

    particles[slot] = p;
}
