// Shared definitions for the GPU particle kernels and draws.
#import "../common/constants.wgsl"
//
// The GPU backend runs the same compiled effect as the CPU backend
// (`crates/acacia-vfx/src/compiled.rs`): every value, every modifier op in
// authored order, the emitter shape and its options, and the instance's
// parameters are encoded into one `GpuProgram` uniform by
// `crates/acacia-vfx/src/gpu/program.rs`, and the kernels interpret it. The
// random draws, the curve tables and the value evaluation below mirror
// `random.rs`, `compiled/lut.rs` and `compiled/values.rs` line for line, so a
// particle with the same seed gets the same values on either backend.
//
// Packed particle layout (144 bytes, 16-byte aligned), matching
// `GpuParticle` in `gpu/program.rs`:
//   offset   0  position         : vec3<f32>  (emitter frame for local space)
//   offset  12  age              : f32
//   offset  16  velocity         : vec3<f32>
//   offset  28  lifetime         : f32
//   offset  32  color            : vec4<f32>  (current, linear RGBA)
//   offset  48  start_color      : vec4<f32>
//   offset  64  rotation         : vec4<f32>  (3D: unit quaternion; 2D: angle in x)
//   offset  80  start_rotation   : vec4<f32>
//   offset  96  angular_velocity : vec3<f32>  (3D: rad/s per axis; 2D: rate in x)
//   offset 108  size             : f32
//   offset 112  custom_data      : vec4<f32>
//   offset 128  start_size       : f32
//   offset 132  frame            : f32        (texture sheet cell)
//   offset 136  seed             : u32
//   offset 140  flags            : u32

struct Particle {
    position: vec3<f32>,
    age: f32,
    velocity: vec3<f32>,
    lifetime: f32,
    color: vec4<f32>,
    start_color: vec4<f32>,
    rotation: vec4<f32>,
    start_rotation: vec4<f32>,
    angular_velocity: vec3<f32>,
    size: f32,
    custom_data: vec4<f32>,
    start_size: f32,
    frame: f32,
    seed: u32,
    flags: u32,
};

// Set while a slot holds a live particle.
const PARTICLE_ALIVE: u32 = 1u;
// Set by the spawn kernel; the next sim pass starts the particle's trail at
// its spawn position and clears it.
const PARTICLE_NEW: u32 = 2u;

// `dead_indices` header: [0] = free slot count, [1] = particles spawned so far
// (the next spawn index); the free slots follow from DEAD_LIST_BASE.
const DEAD_LIST_BASE: u32 = 2u;

// One compiled value (`CompiledValue` / `CompiledColor`), 48 bytes.
//   head.x : kind | components << 8 | per_component << 16
//   head.y : first curve row
//   head.z : second curve row, or the parameter slot
//   head.w : multiplier (or color intensity) as f32 bits
//   a, b   : constant / range bounds
struct GpuValue {
    head: vec4<u32>,
    a: vec4<f32>,
    b: vec4<f32>,
};

const VALUE_CONSTANT: u32 = 0u;
const VALUE_RANGE: u32 = 1u;
const VALUE_CURVE: u32 = 2u;
const VALUE_RANGE_CURVE: u32 = 3u;
const VALUE_PARAMETER: u32 = 4u;
const VALUE_GRADIENT: u32 = 5u;
const VALUE_TWO_GRADIENTS: u32 = 6u;
const VALUE_RANDOM_COLOR: u32 = 7u;
const VALUE_COLOR_PARAMETER: u32 = 8u;

// One modifier op, 32 bytes.
//   head.x : kind (low byte) | texture-sheet cell count << 8
//   head.y : random channel base
//   head.z : value index
//   head.w : OP_LOCAL | integer setting << 8 (noise octaves, sheet cycles)
//   f      : per-kind settings (see the sim kernel)
struct GpuOp {
    head: vec4<u32>,
    f: vec4<f32>,
};

const OP_GRAVITY: u32 = 0u;
const OP_FORCE: u32 = 1u;
const OP_VELOCITY_OFFSET: u32 = 2u;
const OP_NOISE: u32 = 3u;
const OP_DRAG: u32 = 4u;
const OP_LIMIT_VELOCITY: u32 = 5u;
const OP_INHERIT_CURRENT: u32 = 6u;
const OP_COLOR: u32 = 7u;
const OP_SIZE: u32 = 8u;
const OP_ROTATION: u32 = 9u;
const OP_TEXTURE_SHEET: u32 = 10u;
// head.w bit: the op's vector is authored in the emitter's frame.
const OP_LOCAL: u32 = 1u;

// The emitter shape and its options (`CompiledShape`), 96 bytes.
//   head    : form, emit_from, placed, mesh triangle count
//   size    : Sphere/Hemisphere x = radius; Cone x = angle, y = radius;
//             Box xyz = half extents
//   options : x = arc, y = randomize, z = spherize
//   rotation: unit quaternion (x, y, z, w)
struct GpuShape {
    head: vec4<u32>,
    size: vec4<f32>,
    options: vec4<f32>,
    rotation: vec4<f32>,
    offset: vec4<f32>,
    scale: vec4<f32>,
};

const SHAPE_POINT: u32 = 0u;
const SHAPE_SPHERE: u32 = 1u;
const SHAPE_HEMISPHERE: u32 = 2u;
const SHAPE_CONE: u32 = 3u;
const SHAPE_BOX: u32 = 4u;
const SHAPE_MESH_SURFACE: u32 = 5u;
const SHAPE_CIRCLE: u32 = 6u;
const SHAPE_EDGE: u32 = 7u;
const SHAPE_RECTANGLE: u32 = 8u;

const EMIT_FROM_VOLUME: u32 = 0u;
const EMIT_FROM_SHELL: u32 = 1u;

const MAX_VALUES: u32 = 64u;
const MAX_OPS: u32 = 32u;
const MAX_PARAMETERS: u32 = 32u;
const MAX_INHERIT: u32 = 8u;

// Program flags (`flags.x`).
const PROGRAM_LOCAL: u32 = 1u;
const PROGRAM_HAS_COLOR_OP: u32 = 2u;
const PROGRAM_HAS_SIZE_OP: u32 = 4u;
const PROGRAM_TRAIL: u32 = 8u;
// The effect's sub-emitters fire on these parent-particle events.
const PROGRAM_FIRES_BIRTH: u32 = 16u;
const PROGRAM_FIRES_DEATH: u32 = 32u;
const PROGRAM_FIRES_COLLISION: u32 = 64u;
// The emitter is 2D: shapes, noise and forces stay in the XY plane.
const PROGRAM_PLANAR: u32 = 128u;

// The compiled effect plus this instance's parameters. Must match
// `GpuProgram` in `gpu/program.rs` byte for byte.
struct GpuProgram {
    // lifetime, speed, size, rotation value indices
    initial: vec4<u32>,
    // angular velocity, color value indices, op count, inherit count
    counts: vec4<u32>,
    // x = PROGRAM_* flags, y = trail width value index
    flags: vec4<u32>,
    shape: GpuShape,
    // x = value index, y = random channel of each `Initial` inherit factor
    inherit: array<vec4<u32>, 8>,
    ops: array<GpuOp, 32>,
    values: array<GpuValue, 64>,
    parameters: array<vec4<f32>, 32>,
};

// One simulation step. Must match `GpuStep` in `gpu/program.rs`.
struct GpuStep {
    // x = dt, y = seconds since playback started, z = trail residual,
    // w = trail interval
    time: vec4<f32>,
    // x = capacity, y = particles to spawn, z = first spawn record,
    // w = spawn record count
    spawn: vec4<u32>,
    // x = emitter seed (32-bit), y = trail shift, z = STEP_* flags,
    // w = draw index count (6 for a quad)
    misc: vec4<u32>,
    // Emitter world position (w unused).
    emitter_position: vec4<f32>,
    // Emitter world rotation (unit quaternion).
    emitter_rotation: vec4<f32>,
    // World-space emitter velocity (w unused).
    emitter_velocity: vec4<f32>,
    // x = the most live particles a spawn admits up to (0 = the capacity),
    // yzw unused.
    limits: vec4<u32>,
};

// Step flag: trail samples are taken on a timer (`time.w > 0`).
const STEP_TRAIL_TIMED: u32 = 1u;
// Step flag: record sub-emitter trigger events (the frame's own step; prewarm
// and seek steps release nothing).
const STEP_CAPTURE: u32 = 2u;

// Sub-emitter trigger events, one region per kind. `events` words:
//   [0..3)  events recorded per kind this frame (may pass the capacity)
//   [3]     capacity per kind
//   EVENT_BASE + (kind * capacity + i) * EVENT_WORDS: one event,
//           position.xyz, parent seed, direction.xyz, unused
const EVENT_BIRTH: u32 = 0u;
const EVENT_DEATH: u32 = 1u;
const EVENT_COLLISION: u32 = 2u;
const EVENT_CAPACITY: u32 = 3u;
const EVENT_BASE: u32 = 4u;
const EVENT_WORDS: u32 = 8u;

// One spawn batch: `count` particles evaluated at cycle progress `x`, with
// optional per-particle overrides from `emit_with`. Must match `SpawnRecord`
// in `gpu/program.rs`.
//   head             : first spawn (prefix), count, SPAWN_HAS_* flags, unused
//   values           : x = progress, y = lifetime, z = size
//   rotation         : the start rotation, in the particle's rotation lanes
//   angular_velocity : xyz = the particle's angular-velocity lanes
// The rotation, angular velocity and custom data arrive already made finite.
struct SpawnRecord {
    head: vec4<u32>,
    values: vec4<f32>,
    rotation: vec4<f32>,
    angular_velocity: vec4<f32>,
    position: vec4<f32>,
    velocity: vec4<f32>,
    color: vec4<f32>,
    custom_data: vec4<f32>,
};

const SPAWN_HAS_POSITION: u32 = 1u;
const SPAWN_HAS_VELOCITY: u32 = 2u;
const SPAWN_HAS_LIFETIME: u32 = 4u;
const SPAWN_HAS_SIZE: u32 = 8u;
const SPAWN_HAS_ROTATION: u32 = 16u;
const SPAWN_HAS_ANGULAR_VELOCITY: u32 = 32u;
const SPAWN_HAS_COLOR: u32 = 64u;
const SPAWN_SHAPE_OFFSET: u32 = 128u;
const SPAWN_HAS_CUSTOM_DATA: u32 = 256u;

// Fixed random channels (`random::channel`).
const CHANNEL_SPEED: u32 = 0x1234u;
const CHANNEL_LIFETIME: u32 = 0x5678u;
const CHANNEL_SIZE: u32 = 0x2000u;
const CHANNEL_ROTATION: u32 = 0x2100u;
const CHANNEL_ANGULAR_VELOCITY: u32 = 0x2200u;
const CHANNEL_COLOR: u32 = 0x2300u;
const CHANNEL_RANDOMIZE_DIRECTION: u32 = 0x3000u;
const CHANNEL_EMIT_FROM: u32 = 0x3200u;
const CHANNEL_TRAIL_WIDTH: u32 = 0x7800u;

const TAU: f32 = TWO_PI;

// Columns per curve row (`compiled::LUT_WIDTH`).
const LUT_WIDTH: u32 = 64u;

// --- Random numbers (`random.rs`) ---

// 32-bit avalanche finalizer; bit-identical to `random::hash_u32`.
fn hash_u32(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u;
    x = x * 0x7feb352du;
    x ^= x >> 15u;
    x = x * 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

// A float in [0, 1) from the top 24 bits; bit-identical to `random::rand_unit`.
fn rand_unit(x: u32) -> f32 {
    return f32(x >> 8u) * (1.0 / 16777216.0);
}

// `random::particle_seed`.
fn particle_seed(emitter_seed: u32, spawn_index: u32) -> u32 {
    return hash_u32(emitter_seed ^ (spawn_index * 0x9e3779b9u));
}

// `ParticleRandom::bits`.
fn rand_bits(seed: u32, channel: u32) -> u32 {
    return hash_u32(seed ^ channel);
}

// `ParticleRandom::unit`.
fn rand_channel(seed: u32, channel: u32) -> f32 {
    return rand_unit(rand_bits(seed, channel));
}

// `ParticleRandom::range`.
fn rand_range(seed: u32, channel: u32, lo: f32, hi: f32) -> f32 {
    return lo + (hi - lo) * rand_channel(seed, channel);
}

// `ParticleRandom::unit_sphere`.
fn rand_unit_sphere(seed: u32, channel_z: u32, channel_azimuth: u32) -> vec3<f32> {
    let z = rand_channel(seed, channel_z) * 2.0 - 1.0;
    let angle = rand_channel(seed, channel_azimuth) * TAU;
    let r = sqrt(max(1.0 - z * z, 0.0));
    return vec3<f32>(r * cos(angle), r * sin(angle), z);
}

// `ParticleRandom::unit_circle`.
fn rand_unit_circle(seed: u32, channel: u32) -> vec2<f32> {
    let angle = rand_channel(seed, channel) * TAU;
    return vec2<f32>(cos(angle), sin(angle));
}

// --- Small helpers ---

fn is_finite_f32(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

// `simulate::finite`: the value, or 0 when it is not finite.
fn finite_or_zero(value: f32) -> f32 {
    return select(0.0, value, is_finite_f32(value));
}

// `simulate::finite_vec4`: a color, or opaque white when any channel is not
// finite.
fn finite_color(value: vec4<f32>) -> vec4<f32> {
    let ok = is_finite_f32(value.x) && is_finite_f32(value.y) && is_finite_f32(value.z)
        && is_finite_f32(value.w);
    return select(vec4<f32>(1.0), value, ok);
}

// Rotate `v` by the unit quaternion `q` (x, y, z, w), in `glam::Quat`'s
// `mul_vec3` form.
fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let b = q.xyz;
    return v * (q.w * q.w - dot(b, b)) + b * (dot(v, b) * 2.0) + cross(b, v) * (q.w * 2.0);
}

// Rotate `v` by the inverse of the unit quaternion `q`.
fn quat_unrotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return quat_rotate(vec4<f32>(-q.xyz, q.w), v);
}

// `glam::Vec3::normalize_or_zero`.
fn normalize_or_zero(v: vec3<f32>) -> vec3<f32> {
    let length_squared = dot(v, v);
    if (length_squared > 0.0 && is_finite_f32(length_squared)) {
        return v * inverseSqrt(length_squared);
    }
    return vec3<f32>(0.0);
}

// `glam::Vec3::normalize_or`.
fn normalize_or(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let length_squared = dot(v, v);
    if (length_squared > 0.0 && is_finite_f32(length_squared)) {
        return v * inverseSqrt(length_squared);
    }
    return fallback;
}

// `SimVec::rotation_from_dir` for 3D: the rotation taking +Y onto `dir`
// (`glam::Quat::from_rotation_arc`), or none for a zero or non-finite `dir`.
fn rotation_from_dir(dir: vec3<f32>) -> vec4<f32> {
    let length_squared = dot(dir, dir);
    if (!is_finite_f32(length_squared) || length_squared <= 1.0e-12) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let to = dir * inverseSqrt(length_squared);
    let d = to.y;
    let one_minus_eps = 1.0 - 2.0 * 1.1920929e-7;
    if (d > one_minus_eps) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (d < -one_minus_eps) {
        // Half a turn about `Vec3::Y.any_orthonormal_vector()` = -Z.
        return vec4<f32>(0.0, 0.0, -1.0, cos(PI * 0.5));
    }
    // cross(+Y, to) = (to.z, 0, -to.x)
    let q = vec4<f32>(to.z, 0.0, -to.x, 1.0 + d);
    return q * inverseSqrt(dot(q, q));
}

// --- Space (`space::SimFrame`) ---

fn program_is_local(program: GpuProgram) -> bool {
    return (program.flags.x & PROGRAM_LOCAL) != 0u;
}

fn program_is_planar(program: GpuProgram) -> bool {
    return (program.flags.x & PROGRAM_PLANAR) != 0u;
}

// A stored position in world space.
fn point_to_world(local: bool, step: GpuStep, point: vec3<f32>) -> vec3<f32> {
    if (local) {
        return quat_rotate(step.emitter_rotation, point) + step.emitter_position.xyz;
    }
    return point;
}

// A world-space position in storage space.
fn point_from_world(local: bool, step: GpuStep, point: vec3<f32>) -> vec3<f32> {
    if (local) {
        return quat_unrotate(step.emitter_rotation, point - step.emitter_position.xyz);
    }
    return point;
}

// A stored vector in world space.
fn vector_to_world(local: bool, step: GpuStep, vector: vec3<f32>) -> vec3<f32> {
    if (local) {
        return quat_rotate(step.emitter_rotation, vector);
    }
    return vector;
}

// A world-space vector in storage space.
fn vector_from_world(local: bool, step: GpuStep, vector: vec3<f32>) -> vec3<f32> {
    if (local) {
        return quat_unrotate(step.emitter_rotation, vector);
    }
    return vector;
}

// A vector authored in the emitter's frame, in storage space.
fn vector_from_emitter(local: bool, step: GpuStep, vector: vec3<f32>) -> vec3<f32> {
    if (local) {
        return vector;
    }
    return quat_rotate(step.emitter_rotation, vector);
}

// --- Noise (`buffer::noise`, `ParticleVec::curl_noise` for Vec3) ---

// A value-noise sample in roughly [-1, 1] from an integer lattice point.
fn lattice_value(ix: i32, iy: i32, iz: i32) -> f32 {
    let h = hash_u32(
        (u32(ix) * 0x8da6b343u) ^ (u32(iy) * 0xd8163841u) ^ (u32(iz) * 0xcb1ab31fu)
    );
    return rand_unit(h) * 2.0 - 1.0;
}

// `a + (b - a) * t`, the CPU noise's interpolation.
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    return a + (b - a) * t;
}

fn fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

// A single octave of 3D value noise in roughly [-1, 1].
fn value_noise3(p: vec3<f32>) -> f32 {
    let pf = floor(p);
    let i = vec3<i32>(pf);
    let f = p - pf;
    let u = vec3<f32>(fade(f.x), fade(f.y), fade(f.z));

    let c000 = lattice_value(i.x, i.y, i.z);
    let c100 = lattice_value(i.x + 1, i.y, i.z);
    let c010 = lattice_value(i.x, i.y + 1, i.z);
    let c110 = lattice_value(i.x + 1, i.y + 1, i.z);
    let c001 = lattice_value(i.x, i.y, i.z + 1);
    let c101 = lattice_value(i.x + 1, i.y, i.z + 1);
    let c011 = lattice_value(i.x, i.y + 1, i.z + 1);
    let c111 = lattice_value(i.x + 1, i.y + 1, i.z + 1);

    let x00 = lerp_f32(c000, c100, u.x);
    let x10 = lerp_f32(c010, c110, u.x);
    let x01 = lerp_f32(c001, c101, u.x);
    let x11 = lerp_f32(c011, c111, u.x);
    let y0 = lerp_f32(x00, x10, u.y);
    let y1 = lerp_f32(x01, x11, u.y);
    return lerp_f32(y0, y1, u.z);
}

// Fractional Brownian motion: summed octaves, normalized to about [-1, 1].
fn fbm3(p: vec3<f32>, octaves: u32) -> f32 {
    let oct = clamp(octaves, 1u, 8u);
    var freq = 1.0;
    var amp = 1.0;
    var sum = 0.0;
    var total = 0.0;
    for (var i = 0u; i < oct; i = i + 1u) {
        sum = sum + value_noise3(p * freq) * amp;
        total = total + amp;
        freq = freq * 2.0;
        amp = amp * 0.5;
    }
    return sum / total;
}

// Curl of a 3-component value-noise potential: a divergence-free flow vector.
fn curl_noise3(p: vec3<f32>, octaves: u32) -> vec3<f32> {
    let eps = 1.0e-3;
    let off1 = vec3<f32>(31.41, 27.18, 16.18);
    let off2 = vec3<f32>(58.20, 99.13, 41.42);

    let p0_y1 = fbm3(p + vec3<f32>(0.0, eps, 0.0), octaves);
    let p0_y0 = fbm3(p - vec3<f32>(0.0, eps, 0.0), octaves);
    let p0_z1 = fbm3(p + vec3<f32>(0.0, 0.0, eps), octaves);
    let p0_z0 = fbm3(p - vec3<f32>(0.0, 0.0, eps), octaves);

    let p1_x1 = fbm3(p + vec3<f32>(eps, 0.0, 0.0) + off1, octaves);
    let p1_x0 = fbm3(p - vec3<f32>(eps, 0.0, 0.0) + off1, octaves);
    let p1_z1 = fbm3(p + vec3<f32>(0.0, 0.0, eps) + off1, octaves);
    let p1_z0 = fbm3(p - vec3<f32>(0.0, 0.0, eps) + off1, octaves);

    let p2_x1 = fbm3(p + vec3<f32>(eps, 0.0, 0.0) + off2, octaves);
    let p2_x0 = fbm3(p - vec3<f32>(eps, 0.0, 0.0) + off2, octaves);
    let p2_y1 = fbm3(p + vec3<f32>(0.0, eps, 0.0) + off2, octaves);
    let p2_y0 = fbm3(p - vec3<f32>(0.0, eps, 0.0) + off2, octaves);

    let inv = 1.0 / (2.0 * eps);
    let dp0_dy = (p0_y1 - p0_y0) * inv;
    let dp0_dz = (p0_z1 - p0_z0) * inv;
    let dp1_dx = (p1_x1 - p1_x0) * inv;
    let dp1_dz = (p1_z1 - p1_z0) * inv;
    let dp2_dx = (p2_x1 - p2_x0) * inv;
    let dp2_dy = (p2_y1 - p2_y0) * inv;

    return vec3<f32>(dp2_dy - dp1_dz, dp0_dz - dp2_dx, dp1_dx - dp0_dy);
}

// --- 2D noise (`ParticleVec::curl_noise` for Vec2) ---

fn lattice_value2(ix: i32, iy: i32) -> f32 {
    let h = hash_u32((u32(ix) * 0x8da6b343u) ^ (u32(iy) * 0xd8163841u));
    return rand_unit(h) * 2.0 - 1.0;
}

// A single octave of 2D value noise in roughly [-1, 1].
fn value_noise2(p: vec2<f32>) -> f32 {
    let pf = floor(p);
    let i = vec2<i32>(pf);
    let f = p - pf;
    let ux = fade(f.x);
    let uy = fade(f.y);
    let c00 = lattice_value2(i.x, i.y);
    let c10 = lattice_value2(i.x + 1, i.y);
    let c01 = lattice_value2(i.x, i.y + 1);
    let c11 = lattice_value2(i.x + 1, i.y + 1);
    let x0 = lerp_f32(c00, c10, ux);
    let x1 = lerp_f32(c01, c11, ux);
    return lerp_f32(x0, x1, uy);
}

fn fbm2(p: vec2<f32>, octaves: u32) -> f32 {
    let oct = clamp(octaves, 1u, 8u);
    var freq = 1.0;
    var amp = 1.0;
    var sum = 0.0;
    var total = 0.0;
    for (var i = 0u; i < oct; i = i + 1u) {
        sum = sum + value_noise2(p * freq) * amp;
        total = total + amp;
        freq = freq * 2.0;
        amp = amp * 0.5;
    }
    return sum / total;
}

// The curl of a scalar value-noise potential: (dpsi/dy, -dpsi/dx).
fn curl_noise2(p: vec2<f32>, octaves: u32) -> vec2<f32> {
    let eps = 1.0e-3;
    let psi_x1 = fbm2(p + vec2<f32>(eps, 0.0), octaves);
    let psi_x0 = fbm2(p - vec2<f32>(eps, 0.0), octaves);
    let psi_y1 = fbm2(p + vec2<f32>(0.0, eps), octaves);
    let psi_y0 = fbm2(p - vec2<f32>(0.0, eps), octaves);
    let inv = 1.0 / (2.0 * eps);
    return vec2<f32>((psi_y1 - psi_y0) * inv, -(psi_x1 - psi_x0) * inv);
}

// A rotation by `angle` about +Z, as a quaternion (`Quat::from_rotation_z`).
fn quat_from_rotation_z(angle: f32) -> vec4<f32> {
    let half = angle * 0.5;
    return vec4<f32>(0.0, 0.0, sin(half), cos(half));
}

// A rotation by `angle` about +Y, as a quaternion (`Quat::from_rotation_y`).
fn quat_from_rotation_y(angle: f32) -> vec4<f32> {
    let half = angle * 0.5;
    return vec4<f32>(0.0, sin(half), 0.0, cos(half));
}

// A rotation about `v` by `length(v)` radians (`Quat::from_scaled_axis`).
fn quat_from_scaled_axis(v: vec3<f32>) -> vec4<f32> {
    let angle = length(v);
    if (angle == 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let half = angle * 0.5;
    return vec4<f32>(v / angle * sin(half), cos(half));
}

// The Hamilton product `a * b` (`Quat * Quat`): `b`'s turn, then `a`'s.
fn quat_mul(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    );
}

// --- Particle rotation (`space::SimVec`) ---
//
// A 3D particle's rotation lanes hold a unit quaternion and its angular
// velocity is radians per second about each axis of its own frame; a 2D
// particle holds its angle and its rate in `x`.

// The rotation an authored angle gives a particle
// (`SimVec::rotation_from_angle`): a turn about +Y in 3D.
fn particle_rotation_from_angle(planar: bool, angle: f32) -> vec4<f32> {
    if (planar) {
        return vec4<f32>(angle, 0.0, 0.0, 0.0);
    }
    return quat_from_rotation_y(angle);
}

// The angular velocity an authored rate gives a particle
// (`SimVec::spin_from_rate`).
fn particle_spin_from_rate(planar: bool, rate: f32) -> vec3<f32> {
    if (planar) {
        return vec3<f32>(rate, 0.0, 0.0);
    }
    return vec3<f32>(0.0, rate, 0.0);
}

// `start` turned by `spin` for `age` seconds (`SimVec::spun`).
fn particle_spun(planar: bool, start: vec4<f32>, spin: vec3<f32>, age: f32) -> vec4<f32> {
    if (planar) {
        return vec4<f32>(start.x + spin.x * age, 0.0, 0.0, 0.0);
    }
    return quat_mul(start, quat_from_scaled_axis(spin * age));
}

// `rotation` turned further by `angle` about the particle's facing axis
// (`SimVec::turned`).
fn particle_turned(planar: bool, rotation: vec4<f32>, angle: f32) -> vec4<f32> {
    if (planar) {
        return vec4<f32>(rotation.x + angle, 0.0, 0.0, 0.0);
    }
    return quat_mul(rotation, quat_from_rotation_y(angle));
}
