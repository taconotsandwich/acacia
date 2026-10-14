// GPU particle simulation uber-shader (Phase 2).
//
// COMPILE-VERIFIED ONLY (no GPU in CI; the base variant is validated via the
// naga parse test after preprocessing the `#ifdef` blocks away).
//
// One thread per particle slot. Mirrors the CPU op executor
// (`simulate/execute.rs`) for the ops the interim GPU path accepts; the
// router sends every other effect to the CPU:
//
//     age += dt;
//     velocity ops: gravity, force, noise (they commute), then drag, then the
//         speed limit;
//     offsets: velocity over lifetime and current inherited velocity, added
//         to this step's motion only;
//     visual ops: color and size multiply the start value, rotation adds;
//     pos += (vel + offset) * dt;
//     if (age >= lifetime) { mark dead }
//
// Modifier blocks are gated by `#ifdef MOD_*` symbols injected by the variant
// system (see `ParticleVariantKey` in gpu/variant.rs). Each unique active-modifier
// set yields one cached variant, exactly like the engine's other variant
// shaders (doc 6b). Only the base variant (no MOD_* defined) is parse-tested
// without a GPU; the gated blocks are compile-verified when a device builds the
// concrete variant.

#import "particle_common.wgsl"

@group(0) @binding(0) var<uniform> params: SimParams;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
// Baked over-lifetime curve/gradient LUTs (color/size/rotation/force/velocity).
// A DEDICATED UNIFORM — uniforms do NOT count against the downlevel
// maxStorageBuffersPerShaderStage = 4 cap (this pass already binds one storage
// buffer; the budget stays well clear). Always bound (a zeroed dummy when the
// emitter has no over-lifetime modifier) so the bind-group LAYOUT is uniform
// across variants; only the active modifiers' tables are ever sampled, inside
// their `#ifdef MOD_*` blocks.
@group(0) @binding(2) var<uniform> luts: OverLifetimeLuts;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.capacity) {
        return;
    }

    var p = particles[idx];
    if ((p.flags & PARTICLE_ALIVE) == 0u) {
        return;
    }

    let dt = params.delta_time;
    p.age = p.age + dt;

    // Normalized age for over-lifetime values; a particle without a lifetime
    // reads the end of its curves, as on the CPU.
    var life_t = 1.0;
    if (p.lifetime > 0.0) {
        life_t = clamp(p.age / p.lifetime, 0.0, 1.0);
    }
    // Motion added this step only (never stored in the velocity).
    var offset = vec3<f32>(0.0);

    // --- 1. Velocity ops ---
    #ifdef MOD_GRAVITY
        p.velocity = p.velocity + params.gravity * dt;
    #endif

    #ifdef MOD_FORCE_OVER_LIFETIME
        // Acceleration over normalized age: vel += force(t) * dt.
        p.velocity = p.velocity + sample_lut_vec4(luts.force, life_t).xyz * dt;
    #endif

    #ifdef MOD_NOISE
        let sample = p.position * params.noise_frequency
            + vec3<f32>(params.elapsed * params.noise_scroll);
        p.velocity = p.velocity
            + curl_noise3(sample, params.noise_octaves) * params.noise_amplitude * dt;
    #endif

    #ifdef MOD_DRAG
        p.velocity = p.velocity * clamp(1.0 - params.drag * dt, 0.0, 1.0);
    #endif

    #ifdef MOD_LIMIT_VELOCITY
        let spd = length(p.velocity);
        let limit = max(params.max_speed, 0.0);
        if (spd > limit && spd > 0.0) {
            let clamped = p.velocity * (limit / spd);
            p.velocity = mix(p.velocity, clamped, clamp(params.velocity_damping, 0.0, 1.0));
        }
    #endif

    // --- 2. Offsets ---
    #ifdef MOD_VELOCITY_OVER_LIFETIME
        offset = offset + sample_lut_vec4(luts.velocity, life_t).xyz;
    #endif

    #ifdef MOD_INHERIT_VELOCITY
        // Current-mode inheritance follows the emitter's motion this step.
        offset = offset + params.emitter_velocity * params.inherit_current_factor;
    #endif

    // --- 3. Visual ops ---
    #ifdef MOD_COLOR_OVER_LIFETIME
        p.color = params.start_color * sample_lut_vec4(luts.color, life_t);
    #endif

    #ifdef MOD_SIZE_OVER_LIFETIME
        p.size = params.start_size * sample_lut_scalar(luts.size, life_t);
    #endif

    #ifdef MOD_ROTATION_OVER_LIFETIME
        p.rotation = params.start_rotation + sample_lut_scalar(luts.rotation, life_t);
    #endif

    // Integrate position with the post-op velocity plus this step's offset
    // (semi-implicit Euler, matching the CPU path).
    p.position = p.position + (p.velocity + offset) * dt;

    // Mark expired particles dead. The compact pass reclaims their slots. Same
    // rule as the CPU `kill_expired`: `age >= lifetime`, so a zero lifetime
    // dies on its first step instead of living forever.
    if (p.age >= p.lifetime) {
        p.flags = p.flags & ~PARTICLE_ALIVE;
    }

    particles[idx] = p;
}
