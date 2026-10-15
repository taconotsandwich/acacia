// GPU particle spawn kernel.
//
// Thread `i` of a step releases the step's `i`-th particle, in the order the
// CPU planner laid the step's batches out (`SpawnRecord`s: the timeline's
// batches, then `emit` / `emit_with` requests). Only the first
// `min(requested, room)` threads spawn, the room being what the spawn limit
// leaves of the free slots: exactly the particles the CPU backend admits
// into its remaining room. Thread `i` takes spawn index
// `spawned + i`, so a particle's seed (and every value drawn from it) matches
// the CPU backend's. `cs_commit` then advances the spawn counter.
//
// Shape sampling mirrors `CompiledShape::sample_3d` (`compiled/shape.rs`) and
// the start values `simulate::initial_values` / `apply_emit_params`
// (`simulate/core.rs`).

#import "particle_common.wgsl"
#import "particle_values.wgsl"
#import "particle_shape.wgsl"

@group(0) @binding(0) var<uniform> program: GpuProgram;
@group(0) @binding(1) var<uniform> step: GpuStep;
@group(0) @binding(2) var luts: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(4) var<storage, read_write> dead_indices: array<u32>;
@group(0) @binding(5) var<storage, read> records: array<SpawnRecord>;
@group(0) @binding(6) var<storage, read> mesh_triangles: array<MeshTriangle>;

// The record thread `i` belongs to.
fn record_for(i: u32) -> SpawnRecord {
    let first = step.spawn.z;
    var record = records[first];
    for (var r = 0u; r < step.spawn.w; r = r + 1u) {
        let candidate = records[first + r];
        if (i >= candidate.head.x && i < candidate.head.x + candidate.head.y) {
            record = candidate;
            break;
        }
    }
    return record;
}

// Particles the step spawns out of the `free` slots: what it asks for, as
// far as the spawn limit (`step.limits.x`, the most live particles; 0 for the
// whole pool) leaves room. A pool above its limit spawns nothing and drains.
fn admitted_count(free: u32) -> u32 {
    let capacity = step.spawn.x;
    var limit = capacity;
    if (step.limits.x != 0u) {
        limit = min(step.limits.x, capacity);
    }
    let live = capacity - free;
    var room = 0u;
    if (limit > live) {
        room = limit - live;
    }
    return min(step.spawn.y, room);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let capacity = step.spawn.x;
    let free = min(dead_indices[0], capacity);
    let admitted = admitted_count(free);
    if (i >= admitted) {
        return;
    }
    let slot = dead_indices[DEAD_LIST_BASE + free - 1u - i];
    if (slot >= capacity) {
        return;
    }
    let record = record_for(i);
    let seed = particle_seed(step.misc.x, dead_indices[1] + i);
    let x = record.values.x;
    let local = program_is_local(program);

    let shape = sample_shape(seed);
    let speed = finite_or_zero(value_scalar(program.initial.y, x, seed, CHANNEL_SPEED));
    let raw_lifetime = value_scalar(program.initial.x, x, seed, CHANNEL_LIFETIME);
    var lifetime = 0.0;
    if (is_finite_f32(raw_lifetime)) {
        lifetime = max(raw_lifetime, 0.0);
    }
    var color = finite_color(value_eval(program.counts.y, x, seed, CHANNEL_COLOR));
    var size = finite_or_zero(value_scalar(program.initial.z, x, seed, CHANNEL_SIZE));
    var rotation = finite_or_zero(value_scalar(program.initial.w, x, seed, CHANNEL_ROTATION));
    var spin = finite_or_zero(
        value_scalar(program.counts.x, x, seed, CHANNEL_ANGULAR_VELOCITY),
    );

    var position: vec3<f32>;
    var velocity: vec3<f32>;
    if (local) {
        // Particles that move with the emitter inherit nothing from it.
        position = shape.position;
        velocity = shape.direction * speed;
    } else {
        var inherit = 0.0;
        for (var k = 0u; k < min(program.counts.w, MAX_INHERIT); k = k + 1u) {
            let factor = program.inherit[k];
            inherit = inherit + value_scalar(factor.x, 0.0, seed, factor.y);
        }
        position = quat_rotate(step.emitter_rotation, shape.position) + step.emitter_position.xyz;
        velocity = quat_rotate(step.emitter_rotation, shape.direction) * speed
            + step.emitter_velocity.xyz * finite_or_zero(inherit);
    }

    let flags = record.head.z;
    if ((flags & SPAWN_HAS_POSITION) != 0u) {
        var at = point_from_world(local, step, record.position.xyz);
        if ((flags & SPAWN_SHAPE_OFFSET) != 0u) {
            at = at + vector_from_emitter(local, step, shape.position);
        }
        position = at;
    }
    if ((flags & SPAWN_HAS_VELOCITY) != 0u) {
        velocity = vector_from_world(local, step, record.velocity.xyz);
    }
    if ((flags & SPAWN_HAS_LIFETIME) != 0u) {
        lifetime = max(finite_or_zero(record.values.y), 0.0);
    }
    if ((flags & SPAWN_HAS_SIZE) != 0u) {
        size = finite_or_zero(record.values.z);
    }
    if ((flags & SPAWN_HAS_ROTATION) != 0u) {
        rotation = finite_or_zero(record.values.w);
    }
    if ((flags & SPAWN_HAS_ANGULAR_VELOCITY) != 0u) {
        spin = finite_or_zero(record.extra.x);
    }
    if ((flags & SPAWN_HAS_COLOR) != 0u) {
        color = finite_color(record.color);
    }

    var p: Particle;
    p.position = position;
    p.age = 0.0;
    p.velocity = velocity;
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

// Advance the spawn counter by what `cs_main` released and drop the taken
// slots from the free list. One thread.
@compute @workgroup_size(1)
fn cs_commit() {
    let free = min(dead_indices[0], step.spawn.x);
    let admitted = admitted_count(free);
    dead_indices[0] = free - admitted;
    dead_indices[1] = dead_indices[1] + admitted;
}
