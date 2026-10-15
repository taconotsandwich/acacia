// GPU sub-emitter release kernels.
//
// After the parent's frame step recorded its trigger events (see
// `record_event` in `particle_sim.wgsl`), each authored sub-emitter releases
// `count` child particles at every event of its kind, into its own particle
// pool. Mirrors `sub_emitter::release` (`sub_emitter.rs`):
//
//   - a child's seed comes from its parent particle's seed and its place in
//     the firing, so it does not depend on the order events were recorded;
//   - the child's shape is oriented so its +Y follows the event direction and
//     placed at the event position, in world space;
//   - start values evaluate at cycle progress zero with the child effect's
//     default parameters (they are encoded in the child's program).
//
// Thread `i` releases child `i % count` of event `i / count`; the first
// `min(events * count, free slots)` threads release. `cs_commit` then drops
// the taken slots from the child's free list.
//
// Step fields used: spawn.x = child capacity, spawn.y = children per event,
// spawn.z = event kind, misc.x = the sub-emitter's seed.

#import "particle_common.wgsl"
#import "particle_values.wgsl"
#import "particle_shape.wgsl"

@group(0) @binding(0) var<uniform> program: GpuProgram;
@group(0) @binding(1) var<uniform> step: GpuStep;
@group(0) @binding(2) var luts: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(4) var<storage, read_write> dead_indices: array<u32>;
// The parent's trigger events.
@group(0) @binding(5) var<storage, read> events: array<u32>;
// Children never sample a mesh (`sample_3d` without surface data): a
// one-element placeholder with `program.shape.head.w == 0`.
@group(0) @binding(6) var<storage, read> mesh_triangles: array<MeshTriangle>;

// Events of this sub-emitter's kind recorded this frame (at most capacity).
fn firings() -> u32 {
    return min(events[min(step.spawn.z, EVENT_COLLISION)], events[EVENT_CAPACITY]);
}

fn admitted_count() -> vec2<u32> {
    let free = min(dead_indices[0], step.spawn.x);
    let total = firings() * step.spawn.y;
    return vec2<u32>(free, min(min(total, free), step.limits.x));
}

@compute @workgroup_size(64)
fn cs_release(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let counts = admitted_count();
    let free = counts.x;
    if (i >= counts.y) {
        return;
    }
    let slot = dead_indices[DEAD_LIST_BASE + free - 1u - i];
    if (slot >= step.spawn.x) {
        return;
    }
    let per = max(step.spawn.y, 1u);
    let firing = i / per;
    let child = i % per;
    let kind = min(step.spawn.z, EVENT_COLLISION);
    let base = EVENT_BASE + (kind * events[EVENT_CAPACITY] + firing) * EVENT_WORDS;
    let at = vec3<f32>(
        bitcast<f32>(events[base]),
        bitcast<f32>(events[base + 1u]),
        bitcast<f32>(events[base + 2u]),
    );
    let parent_seed = events[base + 3u];
    let direction = vec3<f32>(
        bitcast<f32>(events[base + 4u]),
        bitcast<f32>(events[base + 5u]),
        bitcast<f32>(events[base + 6u]),
    );

    let seed = particle_seed(step.misc.x, hash_u32(parent_seed) + child);
    let basis = release_basis(direction);
    let shape = sample_shape(seed);
    let speed = finite_or_zero(value_scalar(program.initial.y, 0.0, seed, CHANNEL_SPEED));
    var inherit = 0.0;
    for (var k = 0u; k < min(program.counts.w, MAX_INHERIT); k = k + 1u) {
        let factor = program.inherit[k];
        inherit = inherit + value_scalar(factor.x, 0.0, seed, factor.y);
    }
    let raw_lifetime = value_scalar(program.initial.x, 0.0, seed, CHANNEL_LIFETIME);
    var lifetime = 0.0;
    if (is_finite_f32(raw_lifetime)) {
        lifetime = max(raw_lifetime, 0.0);
    }
    let color = finite_color(value_eval(program.counts.y, 0.0, seed, CHANNEL_COLOR));
    let size = finite_or_zero(value_scalar(program.initial.z, 0.0, seed, CHANNEL_SIZE));
    let rotation = finite_or_zero(value_scalar(program.initial.w, 0.0, seed, CHANNEL_ROTATION));
    let spin = finite_or_zero(
        value_scalar(program.counts.x, 0.0, seed, CHANNEL_ANGULAR_VELOCITY),
    );

    var p: Particle;
    p.position = quat_rotate(basis, shape.position) + at;
    p.age = 0.0;
    p.velocity = quat_rotate(basis, shape.direction) * speed + direction * finite_or_zero(inherit);
    p.lifetime = lifetime;
    p.color = color;
    p.start_color = color;
    p.size = size;
    p.start_size = size;
    p.rotation = rotation;
    p.start_rotation = rotation;
    p.angular_velocity = spin;
    p.frame = 0.0;
    p.seed = seed;
    p.flags = PARTICLE_ALIVE | PARTICLE_NEW;
    particles[slot] = p;
}

// Drop the slots `cs_release` took from the child's free list. One thread.
@compute @workgroup_size(1)
fn cs_commit() {
    let counts = admitted_count();
    dead_indices[0] = counts.x - counts.y;
}
