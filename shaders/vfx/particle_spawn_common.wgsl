// vfx/particle_spawn_common.wgsl - Shared start-channel evaluation and Particle record creation

struct ParticleInitialChannels {
    lifetime: f32,
    color: vec4<f32>,
    size: f32,
    rotation: vec4<f32>,
    spin: vec3<f32>,
};

fn eval_initial_channels(program: GpuProgram, x: f32, seed: u32) -> ParticleInitialChannels {
    let raw_lifetime = value_scalar(program.initial.x, x, seed, CHANNEL_LIFETIME);
    var lifetime = 0.0;
    if (is_finite_f32(raw_lifetime)) {
        lifetime = max(raw_lifetime, 0.0);
    }
    var out: ParticleInitialChannels;
    out.lifetime = lifetime;
    out.color = finite_color(value_eval(program.counts.y, x, seed, CHANNEL_COLOR));
    out.size = finite_or_zero(value_scalar(program.initial.z, x, seed, CHANNEL_SIZE));
    let planar = program_is_planar(program);
    let angle = finite_or_zero(value_scalar(program.initial.w, x, seed, CHANNEL_ROTATION));
    let rate = finite_or_zero(value_scalar(program.counts.x, x, seed, CHANNEL_ANGULAR_VELOCITY));
    out.rotation = particle_rotation_from_angle(planar, angle);
    out.spin = particle_spin_from_rate(planar, rate);
    return out;
}

fn eval_inherit_factor(program: GpuProgram, seed: u32) -> f32 {
    var inherit = 0.0;
    for (var k = 0u; k < min(program.counts.w, MAX_INHERIT); k = k + 1u) {
        let factor = program.inherit[k];
        inherit = inherit + value_scalar(factor.x, 0.0, seed, factor.y);
    }
    return finite_or_zero(inherit);
}

fn build_new_particle(
    position: vec3<f32>,
    velocity: vec3<f32>,
    lifetime: f32,
    color: vec4<f32>,
    size: f32,
    rotation: vec4<f32>,
    spin: vec3<f32>,
    custom_data: vec4<f32>,
    seed: u32,
) -> Particle {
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
    p.custom_data = custom_data;
    p.frame = 0.0;
    p.seed = seed;
    p.flags = PARTICLE_ALIVE | PARTICLE_NEW;
    return p;
}
