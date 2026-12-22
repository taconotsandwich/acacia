// GPU particle simulation kernel.
//
// One thread per particle slot; one dispatch per simulation step. Mirrors the
// CPU step (`simulate/core.rs` `step`, `simulate/execute.rs`) after spawning:
//
//     age += dt
//     color and size restart from their start values when an op scales them;
//     rotation restarts from start_rotation + angular_velocity * age
//     every op of the program, in authored order (`run_ops`)
//     position += (velocity + offset) * dt          (`integrate`)
//     trail history                                 (`ParticleBuffer::record_trail`)
//     retire when age >= lifetime                   (`kill_expired_in`)
//
// Retired slots only lose `PARTICLE_ALIVE` here; the compact kernel returns
// them to the free list.

#import "particle_common.wgsl"
#import "particle_values.wgsl"

@group(0) @binding(0) var<uniform> program: GpuProgram;
@group(0) @binding(1) var<uniform> step: GpuStep;
@group(0) @binding(2) var luts: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;
// TRAIL_SAMPLES positions per slot, newest first (`w` unused); one element
// when the effect draws no trail.
@group(0) @binding(4) var<storage, read_write> trails: array<vec4<f32>>;
// Trigger points for sub-emitters (`particle_events.wgsl`); one header word
// and no room when the effect releases none.
@group(0) @binding(5) var<storage, read_write> events: array<atomic<u32>>;

// Samples per trail (`buffer::TRAIL_SAMPLES`).
const TRAIL_SAMPLES: u32 = 8u;

// Record a trigger event of `kind` for the effect's sub-emitters, when this
// step captures events and the effect fires on `kind`. Events past the
// region's capacity are counted and dropped.
fn record_event(kind: u32, fires: u32, position: vec3<f32>, direction: vec3<f32>, seed: u32) {
    if ((step.misc.z & STEP_CAPTURE) == 0u || (program.flags.x & fires) == 0u) {
        return;
    }
    let capacity = atomicLoad(&events[EVENT_CAPACITY]);
    let at = atomicAdd(&events[kind], 1u);
    if (at >= capacity) {
        return;
    }
    let base = EVENT_BASE + (kind * capacity + at) * EVENT_WORDS;
    atomicStore(&events[base], bitcast<u32>(position.x));
    atomicStore(&events[base + 1u], bitcast<u32>(position.y));
    atomicStore(&events[base + 2u], bitcast<u32>(position.z));
    atomicStore(&events[base + 3u], seed);
    atomicStore(&events[base + 4u], bitcast<u32>(direction.x));
    atomicStore(&events[base + 5u], bitcast<u32>(direction.y));
    atomicStore(&events[base + 6u], bitcast<u32>(direction.z));
}

// A vector an op authored in the emitter's frame (`OP_LOCAL`) or in world
// space, in storage space (`OpContext::spaced_vector`).
fn spaced_vector(local: bool, op_local: bool, value: vec3<f32>) -> vec3<f32> {
    if (op_local) {
        return vector_from_emitter(local, step, value);
    }
    return vector_from_world(local, step, value);
}

// `compiled::sheet_frame`: the sprite-sheet cell for playback `progress`
// looped `cycles` times over `frames` cells.
fn sheet_frame(progress: f32, cycles_in: u32, frames_in: u32) -> u32 {
    let frames = max(frames_in, 1u);
    let cycles = f32(max(cycles_in, 1u));
    let raw = clamp(finite_or_zero(progress), 0.0, 1.0) * cycles;
    var at = 1.0;
    if (raw < cycles) {
        at = fract(raw);
    }
    return min(u32(at * f32(frames)), frames - 1u);
}

// `ParticleBuffer::record_trail` for one particle: shift the history by the
// step's `shift` samples, placing the new ones along this step's path, and
// make sample 0 the current position.
fn record_trail(slot: u32, position: vec3<f32>) {
    let base = slot * TRAIL_SAMPLES;
    let previous = trails[base].xyz;
    let shift = min(step.misc.y, TRAIL_SAMPLES - 1u);
    if (shift > 0u) {
        // samples.copy_within(1..TRAIL_SAMPLES - shift, 1 + shift)
        for (var k = TRAIL_SAMPLES - 1u; k >= 1u + shift; k = k - 1u) {
            trails[base + k] = trails[base + k - shift];
        }
        let dt = step.time.x;
        let residual = step.time.z;
        let interval = step.time.w;
        let timed = (step.misc.z & STEP_TRAIL_TIMED) != 0u;
        for (var j = 0u; j < shift; j = j + 1u) {
            var along = 0.0;
            if (timed) {
                if (dt > 0.0) {
                    along = clamp(1.0 - (residual + f32(j) * interval) / dt, 0.0, 1.0);
                } else {
                    along = 1.0;
                }
            }
            trails[base + 1u + j] = vec4<f32>(previous * (1.0 - along) + position * along, 0.0);
        }
    }
    trails[base] = vec4<f32>(position, 0.0);
}

// A 2D emitter's authored vectors lose their Z, as `ParticleVec::from_vec3`
// truncates them on the CPU, so its particles stay in the XY plane.
fn in_plane(planar: bool, v: vec3<f32>) -> vec3<f32> {
    return select(v, vec3<f32>(v.xy, 0.0), planar);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let slot = gid.x;
    if (slot >= step.spawn.x) {
        return;
    }
    var p = particles[slot];
    if ((p.flags & PARTICLE_ALIVE) == 0u) {
        return;
    }

    let dt = step.time.x;
    let local = program_is_local(program);
    let seed = p.seed;
    let flags = program.flags.x;
    let planar = (flags & PROGRAM_PLANAR) != 0u;

    if ((p.flags & PARTICLE_NEW) != 0u) {
        // Born this step: its spawn position and velocity.
        record_event(
            EVENT_BIRTH,
            PROGRAM_FIRES_BIRTH,
            point_to_world(local, step, p.position),
            vector_to_world(local, step, p.velocity),
            seed,
        );
    }

    p.age = p.age + dt;
    var t = 1.0;
    if (p.lifetime > 0.0) {
        t = clamp(p.age / p.lifetime, 0.0, 1.0);
    }
    var offset = vec3<f32>(0.0);

    if ((flags & PROGRAM_HAS_COLOR_OP) != 0u) {
        p.color = p.start_color;
    }
    if ((flags & PROGRAM_HAS_SIZE_OP) != 0u) {
        p.size = p.start_size;
    }
    p.rotation = particle_spun(planar, p.start_rotation, p.angular_velocity, p.age);

    let count = min(program.counts.z, MAX_OPS);
    for (var i = 0u; i < count; i = i + 1u) {
        let op = program.ops[i];
        let kind = op.head.x & 0xffu;
        let channel = op.head.y;
        let value = op.head.z;
        let op_local = (op.head.w & OP_LOCAL) != 0u;
        switch (kind) {
            case OP_GRAVITY: {
                let acceleration = in_plane(planar, value_vec3(value, t, seed, channel));
                p.velocity = p.velocity + vector_from_world(local, step, acceleration) * dt;
            }
            case OP_FORCE: {
                let force = in_plane(planar, value_vec3(value, t, seed, channel));
                p.velocity = p.velocity + spaced_vector(local, op_local, force) * dt;
            }
            case OP_VELOCITY_OFFSET: {
                let velocity = in_plane(planar, value_vec3(value, t, seed, channel));
                offset = offset + spaced_vector(local, op_local, velocity);
            }
            case OP_NOISE: {
                // f.x = frequency, f.y = scroll speed; octaves in head.w >> 8.
                let amplitude = value_scalar(value, t, seed, channel);
                let scroll = step.time.y * op.f.y;
                if (planar) {
                    let point = p.position.xy * op.f.x + vec2<f32>(scroll);
                    let push = curl_noise2(point, op.head.w >> 8u) * (amplitude * dt);
                    p.velocity = p.velocity + vec3<f32>(push, 0.0);
                } else {
                    let point = p.position * op.f.x + vec3<f32>(scroll);
                    let push = curl_noise3(point, op.head.w >> 8u) * (amplitude * dt);
                    p.velocity = p.velocity + push;
                }
            }
            case OP_DRAG: {
                let drag = value_scalar(value, t, seed, channel);
                p.velocity = p.velocity * clamp(1.0 - drag * dt, 0.0, 1.0);
            }
            case OP_LIMIT_VELOCITY: {
                // f.x = damping.
                let limit = max(value_scalar(value, t, seed, channel), 0.0);
                let speed = length(p.velocity);
                if (speed > limit && speed > 0.0) {
                    let target_speed = speed + (limit - speed) * op.f.x;
                    p.velocity = p.velocity * (target_speed / speed);
                }
            }
            case OP_INHERIT_CURRENT: {
                // Local-space particles already move with the emitter.
                if (!local) {
                    let factor = value_scalar(value, t, seed, channel);
                    offset = offset + step.emitter_velocity.xyz * finite_or_zero(factor);
                }
            }
            case OP_COLOR: {
                p.color = p.color * value_eval(value, t, seed, channel);
            }
            case OP_SIZE: {
                p.size = p.size * value_scalar(value, t, seed, channel);
            }
            case OP_ROTATION: {
                p.rotation = particle_turned(planar, p.rotation, value_scalar(value, t, seed, channel));
            }
            case OP_TEXTURE_SHEET: {
                // Cell count in head.x >> 8, cycles in head.w >> 8.
                let progress = value_scalar(value, t, seed, channel);
                let cells = op.head.x >> 8u;
                p.frame = f32(sheet_frame(progress, op.head.w >> 8u, cells));
            }
            default: {}
        }
    }

    let previous = p.position;
    p.position = previous + (p.velocity + offset) * dt;

    if ((flags & PROGRAM_TRAIL) != 0u) {
        if ((p.flags & PARTICLE_NEW) != 0u) {
            // A new particle's whole history is its spawn point.
            let base = slot * TRAIL_SAMPLES;
            for (var k = 0u; k < TRAIL_SAMPLES; k = k + 1u) {
                trails[base + k] = vec4<f32>(previous, 0.0);
            }
        }
        record_trail(slot, p.position);
    }
    p.flags = p.flags & ~PARTICLE_NEW;

    if (p.age >= p.lifetime) {
        p.flags = p.flags & ~PARTICLE_ALIVE;
        record_event(
            EVENT_DEATH,
            PROGRAM_FIRES_DEATH,
            point_to_world(local, step, p.position),
            vector_to_world(local, step, p.velocity),
            seed,
        );
    }
    particles[slot] = p;
}
