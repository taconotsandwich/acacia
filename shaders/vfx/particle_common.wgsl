// Shared definitions for the GPU particle compute pipeline (Phase 2).
//
// COMPILE-VERIFIED ONLY: these compute kernels cannot be executed in CI (no
// GPU). They are validated by a naga parse test (`gpu::shaders` tests) which
// catches WGSL syntax/type errors without a device. The Rust orchestration that
// dispatches them is likewise compile-verified only.
//
// This file is `#import`ed by particle_spawn / particle_sim / particle_compact.
// It defines the packed per-particle struct and the SimParams uniform shared by
// every stage. A *packed* (AoS) layout is used rather than SoA: it keeps a
// single storage binding per particle buffer (simpler bind groups) and matches
// the `ParticleGpu` Rust struct in `gpu/buffers.rs` byte-for-byte.
//
// Packed particle layout (64 bytes, 16-byte aligned):
//   offset  0  position : vec3<f32>
//   offset 12  age      : f32
//   offset 16  velocity : vec3<f32>
//   offset 28  lifetime : f32
//   offset 32  color    : vec4<f32>   (linear RGBA)
//   offset 48  size     : f32
//   offset 52  rotation : f32         (screen-space roll, radians)
//   offset 56  seed     : u32         (per-particle RNG stream)
//   offset 60  flags    : u32         (bit 0 = alive)

struct Particle {
    position: vec3<f32>,
    age: f32,
    velocity: vec3<f32>,
    lifetime: f32,
    color: vec4<f32>,
    size: f32,
    rotation: f32,
    seed: u32,
    flags: u32,
};

// Bit set in `Particle.flags` while a slot holds a live particle.
const PARTICLE_ALIVE: u32 = 1u;

// Per-frame simulation parameters, uploaded by the CPU each frame. The CPU still
// owns spawn-count math, bursts, and emitter lifecycle (spec §10); only the
// per-particle work runs here.
struct SimParams {
    // Seconds since the previous step.
    delta_time: f32,
    // Total seconds the emitter has been alive (drives time-scrolling noise).
    elapsed: f32,
    // Number of particles the spawn kernel should emit this frame (already
    // clamped to free slots + the global/GPU budget on the CPU).
    spawn_count: u32,
    // Total slot capacity of the particle buffer (== max_particles).
    capacity: u32,

    // Spawn shape / range parameters (mirrors the CPU spawn path inputs).
    emitter_position: vec3<f32>,
    spawn_base_seed: u32,
    emitter_velocity: vec3<f32>,
    // x = speed min, y = speed max, z = lifetime min, w = lifetime max.
    speed_lifetime_range: vec4<f32>,

    // --- Modifier uniforms (only the active ones are referenced by a variant) ---
    // Gravity / constant acceleration.
    gravity: vec3<f32>,
    drag: f32,
    // Curl-noise turbulence.
    noise_frequency: f32,
    noise_amplitude: f32,
    noise_scroll: f32,
    noise_octaves: u32,
    // LimitVelocity.
    max_speed: f32,
    velocity_damping: f32,
    // InheritVelocity factors. `initial` is applied once by the spawn kernel
    // (InheritMode::Initial); `current` is added each frame by the sim kernel's
    // MOD_INHERIT_VELOCITY block (InheritMode::Current). Both are 0.0 when the
    // matching modifier is absent (no inheritance), matching the CPU path.
    inherit_initial_factor: f32,
    inherit_current_factor: f32,

    // --- Emitter shape (sampled by the spawn kernel) ---
    // Packed analytic-shape parameters, interpreted per `shape_kind`. A single
    // vec4 covers every shape: Sphere/Hemisphere use .x = radius; Cone uses
    // .x = half_angle, .y = base radius; Box uses .xyz = half_extents. The vec4 is
    // 16-byte aligned, so it lands at offset 112 (the scalar run above ends there).
    shape_params: vec4<f32>,
    // Which emitter shape to sample (matches `ShapeKind` in gpu/mod.rs):
    //   0 = Point, 1 = Sphere, 2 = Hemisphere, 3 = Cone, 4 = Box, 5 = MeshSurface.
    shape_kind: u32,
    // Triangle count of the bound mesh-triangle storage buffer (the upper bound
    // for the MeshSurface cumulative-area binary search). 0 for every other shape
    // (a 1-element dummy buffer is still bound so the layout is uniform, but the
    // kernel never reads it). Offset 132.
    mesh_triangle_count: u32,
    // Padding to round the struct to a 16-byte multiple (uniform alignment),
    // mirroring `SimParams::_pad_shape` on the Rust side. These MUST be separate
    // scalars (4-byte aligned, offsets 136/140): a `vec2<u32>`/`vec3<u32>` would
    // re-align and naga would inflate the struct past 144, diverging from the
    // packed Rust layout.
    _pad_shape_0: u32,
    _pad_shape_1: u32,

    // --- Spawn-time start values (read by the spawn kernel) ---
    // Initial per-particle color/size/rotation written at spawn. These mirror the
    // CPU spawn defaults (opaque white, size 1.0, rotation 0.0 — see
    // `ParticleBuffer::push`); over-lifetime modifiers may overwrite them in the
    // sim pass. A `vec4<f32>` is 16-byte aligned, so it lands at offset 144 (the
    // scalar run above ends at 144), keeping the struct std140-coherent.
    start_color: vec4<f32>,
    // Offset 160 / 164. Two trailing scalar pads round the struct to 176 (a
    // 16-byte multiple); they MUST stay scalars (NOT a vec2) to avoid a 16-byte
    // re-align that would inflate the struct, mirroring `SimParams::_pad_start`.
    start_size: f32,
    start_rotation: f32,
    _pad_start_0: u32,
    _pad_start_1: u32,

    // --- Emitter transform (read by the spawn kernel) ---
    // Emitter world rotation as a unit quaternion (x, y, z, w), applied to the
    // sampled spawn position and direction like the CPU spawn path's `rotate`.
    // Offset 176; the struct ends at 192.
    emitter_rotation: vec4<f32>,
};

// Rotate `v` by the unit quaternion `q` (x, y, z, w): v + 2w(q×v) + 2q×(q×v).
fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

// Baked over-lifetime curve/gradient lookup tables (spec §10 `sample_gradient` /
// `sample_curve`). Uploaded in a DEDICATED UNIFORM buffer (bound by the sim pass
// at @group(0) @binding(2)) — NOT a storage buffer, so it does not count against
// the downlevel maxStorageBuffersPerShaderStage = 4 cap. Must match
// `OverLifetimeLuts` in `gpu/mod.rs` byte-for-byte (std140, 896 bytes).
//
// Each active curve/gradient is baked CPU-side to 16 evenly-spaced taps over
// normalized lifetime [0, 1]. Color + the Vec3 force/velocity curves are one
// vec4 per tap (color = RGBA; force/velocity = xyz, w unused). The SCALAR size
// and rotation curves are packed 4 taps per vec4 (`array<vec4<f32>, 4>`) to avoid
// std140's 16-byte-per-scalar waste an `array<f32, 16>` would incur. Sample with
// `sample_lut_*` below; inactive tables are zeroed and never read.
struct OverLifetimeLuts {
    color: array<vec4<f32>, 16>,    // offset 0
    force: array<vec4<f32>, 16>,    // offset 256 (xyz = acceleration)
    velocity: array<vec4<f32>, 16>, // offset 512 (xyz = velocity offset)
    size: array<vec4<f32>, 4>,      // offset 768 (16 taps, 4 per vec4)
    rotation: array<vec4<f32>, 4>,  // offset 832 (16 taps, 4 per vec4)
};

// Number of taps per baked LUT (matches `LUT_TAPS` in gpu/mod.rs).
const LUT_TAPS: u32 = 16u;
// f32 index of the last tap (for scaling `life_t` into [0, LUT_TAPS-1]).
const LUT_LAST_F: f32 = 15.0;

// Fractional tap coordinate for `life_t` in [0, 1]: `life_t * (LUT_TAPS - 1)`,
// returning `(lo_index, hi_index, frac)` for a `mix()` between the bracketing
// taps. `life_t` is assumed already clamped to [0, 1] by the caller.
fn lut_coord(life_t: f32) -> vec3<f32> {
    let f = clamp(life_t, 0.0, 1.0) * LUT_LAST_F;
    let lo = floor(f);
    let hi = min(lo + 1.0, LUT_LAST_F);
    return vec3<f32>(lo, hi, f - lo);
}

// Sample a `vec4`-per-tap LUT (color / force / velocity) at `life_t`.
fn sample_lut_vec4(lut: array<vec4<f32>, 16>, life_t: f32) -> vec4<f32> {
    let c = lut_coord(life_t);
    return mix(lut[u32(c.x)], lut[u32(c.y)], c.z);
}

// Read tap `i` (0..15) of a scalar LUT packed 4 taps per vec4.
fn scalar_tap(lut: array<vec4<f32>, 4>, i: u32) -> f32 {
    return lut[i / 4u][i % 4u];
}

// Sample a scalar LUT (size / rotation), packed 4 taps per vec4, at `life_t`.
fn sample_lut_scalar(lut: array<vec4<f32>, 4>, life_t: f32) -> f32 {
    let c = lut_coord(life_t);
    return mix(scalar_tap(lut, u32(c.x)), scalar_tap(lut, u32(c.y)), c.z);
}

// Hash-based RNG (matches the spirit of the CPU `rng` module: deterministic,
// finite). A 32-bit avalanche finalizer turns a counter into a well-mixed u32.
fn hash_u32(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u;
    x = x * 0x7feb352du;
    x ^= x >> 15u;
    x = x * 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

// Map a u32 to a float in [0, 1).
fn rand_unit(x: u32) -> f32 {
    return f32(x >> 8u) * (1.0 / 16777216.0);
}

// A value-noise sample in roughly [-1, 1] from an integer lattice point.
fn lattice_value(ix: i32, iy: i32, iz: i32) -> f32 {
    let h = hash_u32(
        u32(ix) * 0x8da6b343u ^ u32(iy) * 0xd8163841u ^ u32(iz) * 0xcb1ab31fu
    );
    return rand_unit(h) * 2.0 - 1.0;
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

    let x00 = mix(c000, c100, u.x);
    let x10 = mix(c010, c110, u.x);
    let x01 = mix(c001, c101, u.x);
    let x11 = mix(c011, c111, u.x);
    let y0 = mix(x00, x10, u.y);
    let y1 = mix(x01, x11, u.y);
    return mix(y0, y1, u.z);
}

// Fractional Brownian motion: summed octaves, normalized to ~[-1, 1].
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

// Curl of a 3-component value-noise potential -> a divergence-free flow vector.
// Mirrors `ParticleVec::curl_noise` for Vec3 on the CPU (central differences).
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
