// ---------------------------------------------------------------------------
// SimParams GPU uniform (must match `struct SimParams` in particle_common.wgsl)
// ---------------------------------------------------------------------------

/// Emitter shape kinds the GPU spawn kernel samples (the 3D forms of an
/// effect's [`EmitterShapeDesc`](crate::effect::EmitterShapeDesc)). Stored in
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

/// One GPU emitter's inputs for a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GpuFrame {
    /// Total slot capacity.
    pub capacity: u32,
    /// Particles the spawn kernel emits, already clamped to free slots.
    pub spawn_count: u32,
    /// Seconds simulated this frame.
    pub delta_time: f32,
    /// Seconds simulated since playback started, after this frame.
    pub elapsed: f32,
    /// Seconds simulated since playback started, before this frame.
    pub elapsed_prev: f32,
    /// Emitter world position.
    pub position: glam::Vec3,
    /// Emitter world velocity.
    pub velocity: glam::Vec3,
    /// Emitter world rotation.
    pub rotation: glam::Quat,
    /// The emitter's authored seed.
    pub seed: u64,
}

/// The per-frame spawn stream offset: whole microseconds of playback before
/// the frame, so consecutive frames draw distinct but reproducible spawn
/// randomness.
fn elapsed_to_stream(elapsed: f32) -> u64 {
    if elapsed.is_finite() {
        (elapsed.max(0.0) * 1_000_000.0) as u64
    } else {
        0
    }
}

/// The `(min, max)` of a scalar start value the GPU draws uniformly (a
/// constant or a range; anything else is routed to the CPU).
fn uniform_range(value: &CompiledValue<f32>, fallback: f32) -> (f32, f32) {
    match *value {
        CompiledValue::Constant(value) => (value, value),
        CompiledValue::Range { min, max, .. } => (min, max),
        _ => (fallback, fallback),
    }
}

fn finite_speed(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn finite_lifetime(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

impl SimParams {
    /// Build the uniform for one emitter frame from its compiled effect.
    ///
    /// Only what the interim GPU kernels can express is read: the plain 3D
    /// shape, uniform speed and lifetime ranges, constant start values and
    /// constant velocity-op parameters. Effects that need more are routed to
    /// the CPU before they reach this point. Velocity ops the effect lacks
    /// stay zero (their `MOD_*` block is not compiled in).
    pub(crate) fn from_compiled(effect: &CompiledEffect, frame: &GpuFrame) -> Self {
        let stream_seed = frame
            .seed
            .wrapping_add(elapsed_to_stream(frame.elapsed_prev));
        // A mesh shape keeps a zero triangle count until the dispatch path
        // binds the triangle buffer; the kernel then spawns like `Point`, as
        // the CPU does while the mesh loads. Shapes without a 3D form spawn
        // like `Point` too.
        let (shape_kind, shape_params) = match effect.shape.form {
            ShapeForm::Sphere { radius } => (ShapeKind::Sphere, [radius, 0.0, 0.0, 0.0]),
            ShapeForm::Hemisphere { radius } => (ShapeKind::Hemisphere, [radius, 0.0, 0.0, 0.0]),
            ShapeForm::Cone { angle, radius } => (ShapeKind::Cone, [angle, radius, 0.0, 0.0]),
            ShapeForm::Box { half_extents } => (
                ShapeKind::Box,
                [half_extents.x, half_extents.y, half_extents.z, 0.0],
            ),
            ShapeForm::MeshSurface => (ShapeKind::MeshSurface, [0.0; 4]),
            ShapeForm::Point
            | ShapeForm::Circle { .. }
            | ShapeForm::Edge { .. }
            | ShapeForm::Rectangle { .. } => (ShapeKind::Point, [0.0; 4]),
        };
        let initial = &effect.initial;
        let speed = uniform_range(&initial.speed, 0.0);
        let lifetime = uniform_range(&initial.lifetime, 1.0);
        let mut p = SimParams {
            delta_time: frame.delta_time,
            elapsed: frame.elapsed,
            spawn_count: frame.spawn_count,
            capacity: frame.capacity,
            emitter_position: frame.position.to_array(),
            spawn_base_seed: (stream_seed as u32) ^ ((stream_seed >> 32) as u32),
            emitter_velocity: frame.velocity.to_array(),
            speed_lifetime_range: [
                finite_speed(speed.0),
                finite_speed(speed.1),
                finite_lifetime(lifetime.0),
                finite_lifetime(lifetime.1),
            ],
            shape_kind: shape_kind as u32,
            shape_params,
            start_color: initial
                .color
                .as_constant()
                .filter(|color| color.is_finite())
                .unwrap_or(glam::Vec4::ONE)
                .to_array(),
            start_size: finite_speed(initial.size.as_constant().unwrap_or(1.0)),
            start_rotation: finite_speed(initial.rotation.as_constant().unwrap_or(0.0)),
            emitter_rotation: frame.rotation.to_array(),
            ..Default::default()
        };
        for op in &effect.ops.ops {
            match &op.op {
                Op::Gravity { acceleration } => {
                    p.gravity = acceleration
                        .as_constant()
                        .unwrap_or(glam::Vec3::ZERO)
                        .to_array();
                }
                Op::Drag { drag } => p.drag = drag.as_constant().unwrap_or(0.0),
                Op::Noise {
                    amplitude,
                    frequency,
                    octaves,
                    scroll_speed,
                } => {
                    p.noise_frequency = *frequency;
                    p.noise_amplitude = amplitude.as_constant().unwrap_or(0.0);
                    p.noise_octaves = *octaves;
                    p.noise_scroll = *scroll_speed;
                }
                Op::LimitVelocity { max_speed, damping } => {
                    p.max_speed = max_speed.as_constant().unwrap_or(f32::INFINITY);
                    p.velocity_damping = *damping;
                }
                Op::InheritCurrent { factor } => {
                    p.inherit_current_factor += finite_speed(factor.as_constant().unwrap_or(0.0));
                }
                _ => {}
            }
        }
        for (factor, _) in &effect.ops.inherit_initial {
            p.inherit_initial_factor += finite_speed(factor.as_constant().unwrap_or(0.0));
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
    /// Bake the over-lifetime tables of `effect`'s ops for an emitter whose
    /// world rotation is `rotation` (which turns emitter-space force and
    /// velocity values into world space).
    ///
    /// Each value is evaluated through the effect's own lookup tables, so a
    /// constant bakes a flat table and a curve the same samples the CPU
    /// reads. Ops the effect lacks leave their table zeroed (never sampled).
    pub(crate) fn from_compiled(effect: &CompiledEffect, rotation: glam::Quat) -> Self {
        let eval = EvalContext {
            luts: &effect.luts,
            parameters: &effect.default_parameters,
        };
        let random = ParticleRandom::new(0);
        let vector = |value: &CompiledValue<glam::Vec3>, local: bool, t: f32| {
            let v = value.eval(t, random, 0, eval);
            let v = if local { rotation * v } else { v };
            [v.x, v.y, v.z, 0.0]
        };
        let mut luts = Self::default();
        for op in &effect.ops.ops {
            match &op.op {
                Op::Force { force, local } => {
                    for (i, slot) in luts.force.iter_mut().enumerate() {
                        *slot = vector(force, *local, lut_tap_t(i));
                    }
                }
                Op::VelocityOffset { velocity, local } => {
                    for (i, slot) in luts.velocity.iter_mut().enumerate() {
                        *slot = vector(velocity, *local, lut_tap_t(i));
                    }
                }
                Op::Color { color } => {
                    for (i, slot) in luts.color.iter_mut().enumerate() {
                        *slot = color.eval(lut_tap_t(i), random, 0, eval).to_array();
                    }
                }
                Op::Size { size } => {
                    for i in 0..LUT_TAPS {
                        luts.size[i / 4][i % 4] = size.eval(lut_tap_t(i), random, 0, eval);
                    }
                }
                Op::Rotation { rotation } => {
                    for i in 0..LUT_TAPS {
                        luts.rotation[i / 4][i % 4] = rotation.eval(lut_tap_t(i), random, 0, eval);
                    }
                }
                _ => {}
            }
        }
        luts
    }
}
