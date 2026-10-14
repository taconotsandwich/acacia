// ---------------------------------------------------------------------------
// SimParams GPU uniform (must match `struct SimParams` in particle_common.wgsl)
// ---------------------------------------------------------------------------

/// Emitter shape kinds the GPU spawn kernel samples (mirrors the analytic
/// [`EmitterShape3D`](crate::shape::EmitterShape3D) variants). Stored in
/// [`SimParams::shape_kind`]; the matching numeric values appear in
/// `particle_spawn.wgsl`'s `switch (params.shape_kind)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ShapeKind {
    /// Spawn at the origin with a random unit-sphere direction.
    Point = 0,
    /// Volume-uniform solid sphere (`shape_params.x = radius`).
    Sphere = 1,
    /// Upper `+Y` half of a solid sphere (`shape_params.x = radius`).
    Hemisphere = 2,
    /// Base-disk position + `+Y` cone-cap direction
    /// (`shape_params.x = half_angle`, `shape_params.y = base radius`).
    Cone = 3,
    /// Uniform within half-extents, outward face normal
    /// (`shape_params.xyz = half_extents`).
    Box = 4,
    /// Area-weighted point on a mesh surface, with the interpolated vertex
    /// normal as the spawn direction. Sampled from the bound mesh-triangle
    /// storage buffer; [`SimParams::mesh_triangle_count`] bounds the search.
    MeshSurface = 5,
}

/// Per-frame simulation parameters uploaded to every GPU compute pass.
///
/// Layout is std140 (uniform) and must match `struct SimParams` in
/// `shaders/vfx/particle_common.wgsl` byte-for-byte. Explicit padding fields
/// (`_pad_*`) reproduce WGSL's vec3/vec4 16-byte alignment; the compile-time
/// assertion below locks the total size to 192 bytes (the shape block lands at
/// offset 112, the spawn `start_color`/`start_size`/`start_rotation` block at
/// 144, and the emitter rotation at 176).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct SimParams {
    /// Seconds since the previous step.
    pub delta_time: f32,
    /// Total seconds the emitter has been alive.
    pub elapsed: f32,
    /// Particles the spawn kernel should emit this frame.
    pub spawn_count: u32,
    /// Total slot capacity (== max_particles).
    pub capacity: u32,

    /// Emitter world position (spawn origin). [`[f32;3]`] at offset 16.
    pub emitter_position: [f32; 3],
    /// Base RNG seed for spawn streams. Offset 28.
    pub spawn_base_seed: u32,

    /// Emitter velocity. [`[f32;3]`] at offset 32.
    pub emitter_velocity: [f32; 3],
    /// Padding so `speed_lifetime_range` lands at the vec4-aligned offset 48.
    pub _pad_vel: u32,

    /// `(speed_min, speed_max, lifetime_min, lifetime_max)`. Offset 48.
    pub speed_lifetime_range: [f32; 4],

    /// Constant acceleration (gravity). [`[f32;3]`] at offset 64.
    pub gravity: [f32; 3],
    /// Linear drag coefficient. Offset 76.
    pub drag: f32,

    /// Curl-noise spatial frequency. Offset 80.
    pub noise_frequency: f32,
    /// Curl-noise peak amplitude. Offset 84.
    pub noise_amplitude: f32,
    /// Curl-noise scroll speed. Offset 88.
    pub noise_scroll: f32,
    /// Curl-noise octave count. Offset 92.
    pub noise_octaves: u32,

    /// Speed cap for LimitVelocity. Offset 96.
    pub max_speed: f32,
    /// Blend toward the clamped speed for LimitVelocity. Offset 100.
    pub velocity_damping: f32,
    /// Inherited-velocity factor applied ONCE at spawn (`InheritMode::Initial`).
    /// Read by the spawn kernel; `0.0` when no `Initial` modifier is present, so
    /// a GPU emitter with no inherit modifier inherits nothing — matching the CPU
    /// `spawn::initial_inherited_velocity`. Offset 104.
    pub inherit_initial_factor: f32,
    /// Inherited-velocity factor applied EACH frame in sim (`InheritMode::Current`).
    /// Read by the sim kernel's `MOD_INHERIT_VELOCITY` block; `0.0` when no
    /// `Current` modifier is present. Offset 108.
    pub inherit_current_factor: f32,

    /// Packed emitter-shape parameters, interpreted by the spawn kernel per
    /// [`shape_kind`](Self::shape_kind). A single `vec4` covers every analytic
    /// shape: Sphere/Hemisphere use `.x = radius`; Cone uses `.x = half_angle`
    /// and `.y = base radius`; Box uses `.xyz = half_extents`. 16-byte aligned
    /// (the WGSL `vec4<f32>` alignment) so it lands at offset 112.
    pub shape_params: [f32; 4],

    /// Which emitter shape the spawn kernel samples (a [`ShapeKind`]
    /// discriminant). Offset 128. `MeshSurface` is [`ShapeKind::MeshSurface`],
    /// sampled from the bound mesh-triangle storage buffer.
    pub shape_kind: u32,
    /// Number of triangles in the bound mesh-triangle storage buffer (the upper
    /// bound for the spawn kernel's cumulative-area binary search). `0` for every
    /// non-`MeshSurface` shape (a 1-element dummy mesh buffer is still bound to
    /// keep the bind-group layout uniform, but the kernel never reads it). The
    /// total surface area is NOT carried here — it is the last triangle's
    /// cumulative area, read straight from the buffer. Offset 132.
    pub mesh_triangle_count: u32,
    /// Padding so the shape block stays a multiple of 16 (the uniform alignment).
    /// Offsets 136 / 140. Kept as scalar `u32`s (NOT a `vec2`/`vec3`) to avoid a
    /// 16-byte re-alignment that would inflate the struct.
    pub _pad_shape: [u32; 2],

    /// Initial per-particle color written at spawn (linear RGBA). Read by the
    /// spawn kernel; defaults to opaque white (the CPU spawn default — see
    /// [`ParticleBuffer::push`](crate::buffer::ParticleBuffer::push)). A `[f32; 4]`
    /// 16-byte aligned, so it lands at offset 144. Over-lifetime modifiers may
    /// overwrite the color in the sim pass.
    pub start_color: [f32; 4],
    /// Initial per-particle size written at spawn (defaults to `1.0`). Offset 160.
    pub start_size: f32,
    /// Initial per-particle rotation (radians) written at spawn (defaults to
    /// `0.0`). Offset 164.
    pub start_rotation: f32,
    /// Padding so the struct's total size stays a multiple of 16. Offsets
    /// 168 / 172. Scalar `u32`s (NOT a `vec2`) for the same reason as
    /// `_pad_shape`.
    pub _pad_start: [u32; 2],

    /// Emitter world rotation as a unit quaternion `(x, y, z, w)`, applied to
    /// the sampled spawn position and direction exactly like the CPU spawn
    /// path's `rotate`. Identity unless the caller sets it. Offset 176.
    pub emitter_rotation: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<SimParams>() == 192,
    "SimParams must be 192 bytes to match the WGSL std140 layout"
);

impl SimParams {
    /// Build the uniform from a [`GpuSpawnStep`](crate::emitter::GpuSpawnStep)'s
    /// transform/timeline plus the resolved effect's spawn ranges and modifier
    /// parameters. The caller has already clamped `spawn_count` to GPU free
    /// slots. Modifier fields default to zero when the effect lacks that
    /// modifier (the corresponding `MOD_*` block is then not compiled in).
    // Each parameter is an independent per-frame input the GPU uniform needs;
    // bundling them into a struct would just move the boilerplate to the call
    // site (mirrors the `simulate_step_with` / `spawn_rate` `#[allow]`s).
    //
    // `elapsed_prev` (the emitter's elapsed time BEFORE this step's `dt`) is
    // folded into the spawn seed exactly like the CPU re-seeds each step
    // (`Rng::new(seed + elapsed_to_stream(elapsed_prev))`), so consecutive GPU
    // frames draw distinct — yet deterministic — spawn randomness instead of the
    // same per-thread values every frame. `elapsed` (== `elapsed_now`) still
    // drives the noise-scroll term, matching the CPU `ModifierContext.elapsed`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_effect(
        effect: &crate::effect::ParticleEffect,
        capacity: u32,
        spawn_count: u32,
        delta_time: f32,
        elapsed: f32,
        elapsed_prev: f32,
        emitter_position: glam::Vec3,
        emitter_velocity: glam::Vec3,
        seed: u64,
    ) -> Self {
        use crate::effect::{EmitterShapeDesc, InheritModeDesc, ModifierDesc};
        // Mirror the CPU spawn re-seed: fold the microsecond per-step stream
        // offset into the 64-bit seed BEFORE collapsing to the u32 the spawn
        // kernel hashes. Same seed + same elapsed sequence replays identically;
        // a different `elapsed_prev` (i.e. the next frame) yields a different
        // stream, decorrelating per-frame spawn randomness (no banding).
        let stream_seed = seed.wrapping_add(crate::simulate::elapsed_to_stream(elapsed_prev));
        // Map the serialized 3D shape descriptor to the GPU `shape_kind` + packed
        // `shape_params` the spawn kernel reads. This mirrors the analytic CPU
        // shapes in `shape.rs::EmitterShape3D::sample`. `MeshSurface` maps to its
        // own kind; the caller (dispatch path) resolves the mesh and overwrites
        // `mesh_triangle_count` once the triangle buffer is bound — until then
        // `mesh_triangle_count == 0`, which the kernel treats as "no triangles"
        // and falls back to Point, exactly like the CPU `MeshSurface`-without-data
        // path. The 2D-only variants (Circle/Edge/Rectangle) have no 3D sampler
        // and fall back to Point (origin + random unit-sphere direction).
        let (shape_kind, shape_params) = match &effect.shape {
            EmitterShapeDesc::Sphere { radius } => (ShapeKind::Sphere, [*radius, 0.0, 0.0, 0.0]),
            EmitterShapeDesc::Hemisphere { radius } => {
                (ShapeKind::Hemisphere, [*radius, 0.0, 0.0, 0.0])
            }
            // The CPU samples the base disk only and ignores `length`, so we pack
            // just the half-angle and base radius.
            EmitterShapeDesc::Cone { angle, radius, .. } => {
                (ShapeKind::Cone, [*angle, *radius, 0.0, 0.0])
            }
            EmitterShapeDesc::Box { half_extents } => (
                ShapeKind::Box,
                [half_extents.x, half_extents.y, half_extents.z, 0.0],
            ),
            EmitterShapeDesc::MeshSurface { .. } => (ShapeKind::MeshSurface, [0.0; 4]),
            EmitterShapeDesc::Point
            | EmitterShapeDesc::Circle { .. }
            | EmitterShapeDesc::Edge { .. }
            | EmitterShapeDesc::Rectangle { .. } => (ShapeKind::Point, [0.0; 4]),
        };
        let mut p = SimParams {
            delta_time,
            elapsed,
            spawn_count,
            capacity,
            emitter_position: emitter_position.to_array(),
            spawn_base_seed: (stream_seed as u32) ^ ((stream_seed >> 32) as u32),
            emitter_velocity: emitter_velocity.to_array(),
            // Sanitize the untrusted `speed_range`/`lifetime_range` endpoints
            // before they reach the spawn shader, so a NaN/inf asset field can't
            // produce NaN velocity/position or a NaN lifetime on the GPU backend
            // (the spawn shader's `rand_range` has no finiteness guard). Uses the
            // same coercion as the CPU spawn path; a no-op for valid effects.
            speed_lifetime_range: [
                crate::spawn::sanitize_speed(effect.speed_range.0),
                crate::spawn::sanitize_speed(effect.speed_range.1),
                crate::spawn::sanitize_lifetime(effect.lifetime_range.0),
                crate::spawn::sanitize_lifetime(effect.lifetime_range.1),
            ],
            shape_kind: shape_kind as u32,
            shape_params,
            // Spawn-time start values mirror the CPU spawn defaults
            // (`ParticleBuffer::push`): opaque white, size 1.0, rotation 0.0. The
            // spawn kernel reads these instead of hardcoding, so authored start
            // values can flow through this seam later. `..Default::default()`
            // below would zero them (black / size 0), so set them explicitly.
            start_color: [1.0, 1.0, 1.0, 1.0],
            start_size: 1.0,
            start_rotation: 0.0,
            // Identity: a zeroed quaternion would collapse every spawn onto
            // the emitter origin.
            emitter_rotation: glam::Quat::IDENTITY.to_array(),
            // Both inherit factors default to 0.0: with NO InheritVelocity
            // modifier the GPU adds zero emitter velocity, exactly like the CPU
            // (`spawn::initial_inherited_velocity` sums nothing; the per-frame
            // `Modifier::apply` for Current is gated by the modifier's presence).
            ..Default::default()
        };
        for m in &effect.modifiers {
            match m {
                ModifierDesc::Gravity { acceleration } => {
                    p.gravity = acceleration.to_array();
                }
                ModifierDesc::LinearDrag { drag } => p.drag = *drag,
                ModifierDesc::Noise {
                    frequency,
                    amplitude,
                    octaves,
                    scroll_speed,
                } => {
                    p.noise_frequency = *frequency;
                    p.noise_amplitude = *amplitude;
                    p.noise_octaves = *octaves;
                    p.noise_scroll = *scroll_speed;
                }
                ModifierDesc::LimitVelocity { max_speed, damping } => {
                    p.max_speed = *max_speed;
                    p.velocity_damping = *damping;
                }
                // Split by mode to match the CPU exactly: `Initial` is folded in
                // once at spawn (spawn kernel reads `inherit_initial_factor`);
                // `Current` is added every frame in sim (sim kernel's
                // MOD_INHERIT_VELOCITY block reads `inherit_current_factor`).
                // Factors accumulate so multiple modifiers of a mode sum, exactly
                // like `spawn::initial_inherited_velocity` / repeated
                // `Modifier::apply`.
                ModifierDesc::InheritVelocity {
                    factor,
                    mode: InheritModeDesc::Initial,
                } => {
                    p.inherit_initial_factor += *factor;
                }
                ModifierDesc::InheritVelocity {
                    factor,
                    mode: InheritModeDesc::Current,
                } => {
                    p.inherit_current_factor += *factor;
                }
                _ => {}
            }
        }
        p
    }
}

// ---------------------------------------------------------------------------
// Over-lifetime modifier LUTs (dedicated uniform; std140)
// ---------------------------------------------------------------------------

/// Number of taps each over-lifetime curve/gradient is baked into. Sampling in
/// the sim shader reconstructs the curve by `mix()`ing between the two taps
/// bracketing `life_t = age / lifetime`. 16 taps reproduces the CPU
/// [`Curve::sample`](crate::curve::Curve::sample) /
/// [`Gradient::sample`](crate::curve::Gradient::sample) within LUT tolerance.
pub const LUT_TAPS: usize = 16;

/// Baked over-lifetime curve/gradient lookup tables, uploaded in a DEDICATED
/// **uniform** buffer bound at the sim pass's `@group(0) @binding(2)`.
///
/// A uniform (not a storage buffer) is used deliberately: the compute pass is at
/// the downlevel `maxStorageBuffersPerShaderStage = 4` cap, and uniforms do not
/// count against it. The layout is std140 and must match `struct OverLifetimeLuts`
/// in `shaders/vfx/particle_common.wgsl` byte-for-byte.
///
/// Each active curve/gradient is baked CPU-side into `LUT_TAPS` evenly-spaced
/// samples over normalized lifetime `[0, 1]`:
///
/// - `color` (a `Gradient<Vec4>`) and the `force` / `velocity` `Curve<Vec3>`s are
///   one `vec4` per tap (color uses RGBA; force/velocity use `xyz`, `w` unused) —
///   `array<vec4<f32>, 16>`.
/// - The SCALAR curves `size` and `rotation` are packed 4 taps per `vec4`
///   (`array<vec4<f32>, 4>`) to avoid std140's 16-byte-per-scalar waste an
///   `array<f32, 16>` would incur.
///
/// Inactive modifiers leave their table zeroed; the sim shader only samples a
/// table inside that modifier's `MOD_*`-gated block, so the zeros are never read.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct OverLifetimeLuts {
    /// Color-over-lifetime gradient, RGBA per tap. Offset 0 (256 bytes).
    pub color: [[f32; 4]; LUT_TAPS],
    /// Force-over-lifetime acceleration curve, `xyz` per tap. Offset 256.
    pub force: [[f32; 4]; LUT_TAPS],
    /// Velocity-over-lifetime offset curve, `xyz` per tap. Offset 512.
    pub velocity: [[f32; 4]; LUT_TAPS],
    /// Size-over-lifetime scalar curve, 4 taps per `vec4`. Offset 768 (64 bytes).
    pub size: [[f32; 4]; LUT_TAPS / 4],
    /// Rotation-over-lifetime scalar curve (radians), 4 taps per `vec4`.
    /// Offset 832 (64 bytes).
    pub rotation: [[f32; 4]; LUT_TAPS / 4],
}

impl Default for OverLifetimeLuts {
    fn default() -> Self {
        Self {
            color: [[0.0; 4]; LUT_TAPS],
            force: [[0.0; 4]; LUT_TAPS],
            velocity: [[0.0; 4]; LUT_TAPS],
            size: [[0.0; 4]; LUT_TAPS / 4],
            rotation: [[0.0; 4]; LUT_TAPS / 4],
        }
    }
}

const _: () = assert!(
    std::mem::size_of::<OverLifetimeLuts>() == 896,
    "OverLifetimeLuts must be 896 bytes to match the WGSL std140 layout \
     (3 * array<vec4,16> + 2 * array<vec4,4>)"
);

/// Normalized lifetime of tap `i` of a `LUT_TAPS`-tap table: `i / (LUT_TAPS - 1)`,
/// so tap 0 is `t = 0` and the last tap is `t = 1`.
#[inline]
fn lut_tap_t(i: usize) -> f32 {
    i as f32 / (LUT_TAPS - 1) as f32
}

impl OverLifetimeLuts {
    /// Bake the over-lifetime LUTs for `effect`'s modifiers.
    ///
    /// Walks the effect's `ModifierDesc` list and, for each over-lifetime
    /// modifier, samples its curve/gradient at the `LUT_TAPS` evenly-spaced taps.
    /// Modifiers absent from the effect leave their table zeroed (never sampled by
    /// the shader). Multiple modifiers of the same kind: the last one wins (the
    /// sim shader has a single block per kind), mirroring how a single GPU block
    /// reads one table. The projected runtime modifier list is used so the bake
    /// goes through the same `Curve`/`Gradient` the CPU samples.
    pub fn from_effect(effect: &crate::effect::ParticleEffect) -> Self {
        use crate::effect::ModifierDesc;
        let mut luts = Self::default();
        for m in &effect.modifiers {
            match m {
                ModifierDesc::ColorOverLifetime { gradient } => {
                    for (i, slot) in luts.color.iter_mut().enumerate() {
                        *slot = gradient.sample(lut_tap_t(i)).to_array();
                    }
                }
                ModifierDesc::ForceOverLifetime { curve } => {
                    for (i, slot) in luts.force.iter_mut().enumerate() {
                        let v = curve.sample(lut_tap_t(i));
                        *slot = [v.x, v.y, v.z, 0.0];
                    }
                }
                ModifierDesc::VelocityOverLifetime { curve } => {
                    for (i, slot) in luts.velocity.iter_mut().enumerate() {
                        let v = curve.sample(lut_tap_t(i));
                        *slot = [v.x, v.y, v.z, 0.0];
                    }
                }
                ModifierDesc::SizeOverLifetime { curve } => {
                    for i in 0..LUT_TAPS {
                        luts.size[i / 4][i % 4] = curve.sample(lut_tap_t(i));
                    }
                }
                ModifierDesc::RotationOverLifetime { curve } => {
                    for i in 0..LUT_TAPS {
                        luts.rotation[i / 4][i % 4] = curve.sample(lut_tap_t(i));
                    }
                }
                _ => {}
            }
        }
        luts
    }
}
