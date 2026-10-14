// GPU particle simulation uber-shader (Phase 2).
//
// COMPILE-VERIFIED ONLY (no GPU in CI; the base variant is validated via the
// naga parse test after preprocessing the `#ifdef` blocks away).
//
// One thread per particle slot. Mirrors the canonical CPU order in
// `simulate.rs` / the spec §10 `cs_main`:
//
//     age += dt;
//     <active modifiers, in the same order as the CPU modifier enum>
//     pos += vel * dt;
//     if (age >= lifetime) { mark dead }
//
// Modifier blocks are gated by `#ifdef MOD_*` symbols injected by the variant
// system (see `ParticleVariantKey` in gpu/mod.rs). Each unique active-modifier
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

    // Normalized lifetime for over-lifetime modifiers (guard divide-by-zero).
    var life_t = 0.0;
    if (p.lifetime > 0.0) {
        life_t = clamp(p.age / p.lifetime, 0.0, 1.0);
    }

    // --- 1. Force / acceleration ---
    #ifdef MOD_GRAVITY
        p.velocity = p.velocity + params.gravity * dt;
    #endif

    #ifdef MOD_FORCE_OVER_LIFETIME
        // Acceleration sampled over normalized lifetime: vel += curve(t) * dt
        // (CPU `Modifier::ForceOverLifetime`). The baked LUT stores xyz per tap.
        p.velocity = p.velocity + sample_lut_vec4(luts.force, life_t).xyz * dt;
    #endif

    // --- 2. Velocity shaping ---
    #ifdef MOD_VELOCITY_OVER_LIFETIME
        // Velocity OFFSET sampled over normalized lifetime: vel += curve(t)
        // (CPU `Modifier::VelocityOverLifetime`; NOT scaled by dt). Ordered before
        // Noise to match the CPU modifier enum order.
        p.velocity = p.velocity + sample_lut_vec4(luts.velocity, life_t).xyz;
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
        if (spd > params.max_speed && spd > 0.0) {
            let clamped = p.velocity * (params.max_speed / spd);
            p.velocity = mix(p.velocity, clamped, clamp(params.velocity_damping, 0.0, 1.0));
        }
    #endif

    #ifdef MOD_INHERIT_VELOCITY
        // Current-mode inheritance: add a fraction of emitter velocity per frame
        // (this block is only compiled in for an `InheritMode::Current` modifier;
        // `Initial` is handled once at spawn and never adds a per-frame block).
        p.velocity = p.velocity + params.emitter_velocity * params.inherit_current_factor;
    #endif

    // --- 3. Visual properties ---
    #ifdef MOD_COLOR_OVER_LIFETIME
        // Per-particle color = gradient(t) (CPU `Modifier::ColorOverLifetime`),
        // sampled from the baked RGBA LUT.
        p.color = sample_lut_vec4(luts.color, life_t);
    #endif

    #ifdef MOD_SIZE_OVER_LIFETIME
        // Per-particle size = curve(t) (CPU `Modifier::SizeOverLifetime`).
        p.size = sample_lut_scalar(luts.size, life_t);
    #endif

    #ifdef MOD_ROTATION_OVER_LIFETIME
        // ABSOLUTE rotation = curve(t) (CPU `Modifier::RotationOverLifetime` SETS
        // the angle, it does NOT integrate an angular velocity). This replaces the
        // old `rotation += dt` integrate-style stand-in.
        p.rotation = sample_lut_scalar(luts.rotation, life_t);
    #endif

    // Integrate position with the post-modifier velocity (semi-implicit Euler,
    // matching the CPU path).
    p.position = p.position + p.velocity * dt;

    // Mark expired particles dead. The compact pass reclaims their slots. Same
    // rule as the CPU `kill_expired`: `age >= lifetime`, so a zero lifetime
    // dies on its first step instead of living forever.
    if (p.age >= p.lifetime) {
        p.flags = p.flags & ~PARTICLE_ALIVE;
    }

    particles[idx] = p;
}
