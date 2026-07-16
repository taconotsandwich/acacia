//! GPU compute backend for particle simulation (spec §10, "GPU Phase").
//!
//! This module is the Phase-2 analogue of the CPU path: instead of running
//! modifiers in Rust and uploading an instance buffer each frame, it keeps each
//! GPU-backed emitter's particles in persistent storage buffers and runs three
//! compute passes per frame — **spawn -> simulate -> compact** — then draws via
//! `draw_indexed_indirect` from a GPU-written args buffer (so the CPU never
//! reads back the alive count).
//!
//! ## What is verified
//!
//! The **compaction property** (the `instance_count` written by the compact pass
//! equals the number of live particles, with `alive_indices` referencing them)
//! is verified on a real device by `tests/gpu_compute.rs`, which also covers the
//! 4-storage-buffer-limit fix (the pipeline would fail to create otherwise). The
//! indirect draw and the full per-frame orchestration still cannot be runtime-
//! verified in headless CI; everything here mirrors the engine's existing compute
//! path (`acacia_render::gpu_cull`) and is split so the CPU-testable parts are
//! isolated:
//!
//! - [`buffers`]: buffer sizing math, the warm/cool [`BufferPool`] reuse, and
//!   the packed [`ParticleGpu`] stride — unit-tested.
//! - [`budget`]: the graceful-degradation decision order — unit-tested.
//! - [`variant`]: [`ParticleVariantKey`] -> `MOD_*` defines and
//!   [`dispatch_size`] — unit-tested.
//! - The WGSL kernels — validated by a **naga parse test** (no device).
//! - The orchestration system + indirect render feature below — **compile-
//!   verified only** (marked inline); they are no-ops without a `GpuDevice`.
//!
//! Submodules are re-exported flatly so callers use `gpu::ParticleGpuBuffers`,
//! `gpu::dispatch_size`, etc.

pub mod budget;
pub mod buffers;
pub mod variant;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use bytemuck::{Pod, Zeroable};

pub use budget::{
    decide_admission, emitter_byte_size, max_particles_for_budget, AdmissionDecision, BudgetState,
};
pub use buffers::{
    BufferPool, ParticleGpu, ParticleGpuBuffers, PoolKey, INDIRECT_ARGS_SIZE, PARTICLE_ALIVE,
    PARTICLE_STRIDE,
};
pub use variant::{dispatch_size, ParticleVariantKey, WORKGROUP_SIZE};

// ---------------------------------------------------------------------------
// Shader sources (embedded so the pipeline builds without filesystem access)
// ---------------------------------------------------------------------------

/// Shared compute definitions (`#import`ed by the three kernels).
pub const PARTICLE_COMMON_SRC: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/vfx/particle_common.wgsl"
));
/// Spawn kernel source (`cs_main`).
pub const PARTICLE_SPAWN_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/particle_spawn.wgsl"));
/// Simulation uber-shader source (`cs_main`, gated `MOD_*` blocks).
pub const PARTICLE_SIM_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/particle_sim.wgsl"));
/// Compaction kernel source (`cs_reset` + `cs_main`).
pub const PARTICLE_COMPACT_SRC: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/shaders/vfx/particle_compact.wgsl"
));

/// Canonical import path the kernels use for the shared file, registered with
/// the preprocessor's source provider.
pub const PARTICLE_COMMON_PATH: &str = "vfx/particle_common.wgsl";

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
/// assertion below locks the total size to 176 bytes (the shape block lands at
/// offset 112, and the spawn `start_color`/`start_size`/`start_rotation` block
/// at 144).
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
}

const _: () = assert!(
    std::mem::size_of::<SimParams>() == 176,
    "SimParams must be 176 bytes to match the WGSL std140 layout"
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

// ---------------------------------------------------------------------------
// Per-emitter GPU state registry (resource)
// ---------------------------------------------------------------------------

/// A cached, uploaded mesh-surface triangle buffer (packed
/// [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu) records) plus its triangle
/// count, keyed by mesh [`AssetId`] in [`GpuParticleState::mesh_cache`]. Built
/// once per unique mesh and reused every frame; the `Arc` keeps the same handle
/// alive across the cache and the per-frame bind group.
#[derive(Clone)]
pub struct MeshGpuBuffer {
    /// The storage buffer of packed triangle records.
    pub buffer: Arc<wgpu::Buffer>,
    /// Number of triangles (== `SimParams::mesh_triangle_count` for this mesh).
    pub triangle_count: u32,
}

/// Owns every GPU emitter's persistent buffers, the shared [`BufferPool`], the
/// running GPU memory budget, and the per-mesh sampling-buffer cache. Inserted
/// lazily once a `GpuDevice` exists, the same way
/// [`VfxRenderResources`](crate::render::VfxRenderResources) is.
///
/// COMPILE-VERIFIED ONLY for anything that allocates / dispatches.
pub struct GpuParticleState {
    /// Persistent buffer set per GPU emitter entity.
    emitters: HashMap<Entity, ParticleGpuBuffers>,
    /// Warm/cool buffer pool shared across emitters.
    pool: BufferPool,
    /// Hard cap on total GPU bytes across all GPU emitters.
    budget_bytes: u64,
    /// Bytes currently committed to live emitter buffers (excludes the pool).
    used_bytes: u64,
    /// Cache of uploaded mesh-surface triangle buffers, keyed by mesh asset id.
    /// Built on first use per mesh and reused across frames (rebuilt only when a
    /// new mesh id appears), so a `MeshSurface` emitter never re-uploads its mesh
    /// every frame.
    mesh_cache: HashMap<AssetId, MeshGpuBuffer>,
    /// Shared 1-element dummy mesh-triangle buffer bound for non-`MeshSurface`
    /// emitters (and `MeshSurface` emitters whose mesh has not resolved yet), so
    /// the spawn bind-group layout stays uniform. Lazily created on first need.
    dummy_mesh: Option<Arc<wgpu::Buffer>>,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for GpuParticleState {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for GpuParticleState {}

impl Resource for GpuParticleState {}

impl Default for GpuParticleState {
    fn default() -> Self {
        Self::new(DEFAULT_GPU_BUDGET_BYTES)
    }
}

/// Default GPU particle memory budget (256 MiB) when none is configured.
pub const DEFAULT_GPU_BUDGET_BYTES: u64 = 256 * 1024 * 1024;

impl GpuParticleState {
    /// Create state with the given GPU memory budget.
    pub fn new(budget_bytes: u64) -> Self {
        Self {
            emitters: HashMap::new(),
            pool: BufferPool::default(),
            budget_bytes,
            used_bytes: 0,
            mesh_cache: HashMap::new(),
            dummy_mesh: None,
        }
    }

    /// Current GPU memory budget in bytes.
    pub fn budget_bytes(&self) -> u64 {
        self.budget_bytes
    }

    /// Bytes committed to live emitter buffers (excludes the reclaimable pool).
    pub fn used_bytes(&self) -> u64 {
        self.used_bytes
    }

    /// Number of emitters with live GPU buffers.
    pub fn emitter_count(&self) -> usize {
        self.emitters.len()
    }

    /// Whether an emitter already has GPU buffers allocated.
    pub fn has_emitter(&self, entity: Entity) -> bool {
        self.emitters.contains_key(&entity)
    }

    /// Snapshot the budget state for an admission decision.
    pub fn budget_state(&self) -> BudgetState {
        BudgetState {
            budget_bytes: self.budget_bytes,
            used_bytes: self.used_bytes,
            reclaimable_bytes: self.pool.warm_bytes(),
        }
    }

    /// Free a GPU emitter's buffers back to the pool (e.g. on a GPU->CPU flip or
    /// despawn). Returns `true` if the emitter had buffers. COMPILE-VERIFIED
    /// ONLY for the pool side effects.
    pub fn release_emitter(&mut self, entity: Entity) -> bool {
        if let Some(buffers) = self.emitters.remove(&entity) {
            self.used_bytes = self.used_bytes.saturating_sub(buffers.byte_size());
            buffers.release(&mut self.pool);
            true
        } else {
            false
        }
    }

    /// Age the warm pool by a frame, dropping buffers idle past the cool
    /// threshold. Call once per frame in the orchestrator.
    pub fn tick_pool(&mut self) -> u64 {
        self.pool.tick_idle()
    }

    /// Reclaim (drop) the entire warm pool, returning the bytes freed. Used by
    /// the budget's first degradation step.
    pub fn reclaim_pool(&mut self) -> u64 {
        self.pool.drain_warm()
    }

    /// Decide how (or whether) to admit a GPU emitter at `requested_max`
    /// particles, then perform the staged side effects and allocate.
    ///
    /// Returns:
    /// - `Some(granted_max)` when the emitter was admitted (possibly with a
    ///   reduced capacity), with buffers now allocated and the `dead_indices`
    ///   free list seeded full (so frame 1 spawn has slots — W3).
    /// - `None` when the emitter must fall back to CPU (no buffers allocated).
    ///
    /// COMPILE-VERIFIED ONLY (allocates GPU buffers).
    pub fn admit_emitter(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        entity: Entity,
        requested_max: u32,
    ) -> Option<u32> {
        let decision = decide_admission(self.budget_state(), requested_max);
        let granted = match decision {
            AdmissionDecision::Admit { max_particles } => max_particles,
            AdmissionDecision::ReclaimThenAdmit { max_particles } => {
                self.reclaim_pool();
                max_particles
            }
            AdmissionDecision::ReclaimAndReduce { max_particles } => {
                self.reclaim_pool();
                max_particles
            }
            AdmissionDecision::FallBackToCpu => return None,
        };
        let buffers = ParticleGpuBuffers::acquire(device, queue, &mut self.pool, granted);
        self.used_bytes = self.used_bytes.saturating_add(buffers.byte_size());
        self.emitters.insert(entity, buffers);
        Some(granted)
    }

    /// Mutable access to an emitter's buffers (for binding/dispatch).
    pub fn emitter_buffers_mut(&mut self, entity: Entity) -> Option<&mut ParticleGpuBuffers> {
        self.emitters.get_mut(&entity)
    }

    /// Immutable access to an emitter's buffers.
    pub fn emitter_buffers(&self, entity: Entity) -> Option<&ParticleGpuBuffers> {
        self.emitters.get(&entity)
    }

    /// Iterate every GPU emitter's `(entity, buffers)`. Used by the indirect
    /// render feature to issue one `draw_indexed_indirect` per emitter from its
    /// GPU-written `indirect_args` + compacted `alive_indices`.
    pub fn iter_emitters(&self) -> impl Iterator<Item = (Entity, &ParticleGpuBuffers)> {
        self.emitters.iter().map(|(&e, b)| (e, b))
    }

    /// The shared 1-element dummy mesh-triangle buffer, creating it on first use.
    ///
    /// Bound at the spawn kernel's mesh-triangle slot for non-`MeshSurface`
    /// emitters so the bind-group layout is uniform; the kernel never reads it
    /// (`mesh_triangle_count == 0`). One element (not zero) so the storage binding
    /// has a non-zero size. COMPILE-VERIFIED ONLY (needs a device).
    pub fn dummy_mesh_buffer(&mut self, device: &wgpu::Device) -> Arc<wgpu::Buffer> {
        self.dummy_mesh
            .get_or_insert_with(|| {
                use wgpu::util::DeviceExt;
                Arc::new(
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("acacia.particles.gpu.mesh_triangles.dummy"),
                        contents: bytemuck::bytes_of(&crate::shape::MeshTriangleGpu::default()),
                        usage: wgpu::BufferUsages::STORAGE,
                    }),
                )
            })
            .clone()
    }

    /// Get the cached mesh-surface triangle buffer for `mesh_id`, building +
    /// uploading it from `data` on a cache miss.
    ///
    /// The packed [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu) records (three
    /// vertex positions, three vertex normals, and the cumulative-area prefix sum
    /// per triangle) are uploaded ONCE per unique mesh id and reused every frame;
    /// the cache is keyed by [`AssetId`] so a `MeshSurface` emitter never rebuilds
    /// its buffer unless the referenced mesh changes. Returns the buffer handle +
    /// triangle count to bind and to write into `SimParams::mesh_triangle_count`.
    ///
    /// COMPILE-VERIFIED ONLY (needs a device); the packing + cache-key behavior is
    /// unit-tested via [`MeshSampleData::gpu_triangles`](crate::shape::MeshSampleData::gpu_triangles)
    /// and `mesh_cache_*` below.
    pub fn mesh_buffer(
        &mut self,
        device: &wgpu::Device,
        mesh_id: AssetId,
        data: &crate::shape::MeshSampleData,
    ) -> MeshGpuBuffer {
        if let Some(entry) = self.mesh_cache.get(&mesh_id) {
            return entry.clone();
        }
        use wgpu::util::DeviceExt;
        let triangles = data.gpu_triangles();
        let buffer = Arc::new(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("acacia.particles.gpu.mesh_triangles"),
                contents: bytemuck::cast_slice(&triangles),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            }),
        );
        let entry = MeshGpuBuffer {
            buffer,
            triangle_count: triangles.len() as u32,
        };
        self.mesh_cache.insert(mesh_id, entry.clone());
        entry
    }

    /// Number of distinct meshes with a cached, uploaded sampling buffer.
    pub fn mesh_cache_len(&self) -> usize {
        self.mesh_cache.len()
    }

    /// Whether a mesh id already has a cached sampling buffer.
    pub fn has_mesh(&self, mesh_id: AssetId) -> bool {
        self.mesh_cache.contains_key(&mesh_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{ModifierDesc, ParticleEffect};
    use glam::Vec3;
    use std::collections::BTreeSet;

    // -- SimParams layout --

    #[test]
    fn sim_params_is_176_bytes() {
        assert_eq!(std::mem::size_of::<SimParams>(), 176);
        // 16-byte alignment is satisfied by the field grouping (the shape vec4
        // lands at offset 112, kind + padding round to 144, then the start_color
        // vec4 at 144 with start_size/rotation + padding rounding to 176).
        assert_eq!(std::mem::size_of::<SimParams>() % 16, 0);
    }

    #[test]
    fn sim_params_from_effect_maps_shape_kind_and_params() {
        use crate::effect::EmitterShapeDesc;
        use glam::Vec3;

        let mk = |shape: EmitterShapeDesc| {
            let effect = ParticleEffect {
                shape,
                ..Default::default()
            };
            SimParams::from_effect(&effect, 100, 4, 0.016, 0.0, 0.0, Vec3::ZERO, Vec3::ZERO, 0)
        };

        // Point (default) -> kind 0, zero params.
        let p = mk(EmitterShapeDesc::Point);
        assert_eq!(p.shape_kind, ShapeKind::Point as u32);
        assert_eq!(p.shape_params, [0.0; 4]);

        // Sphere -> kind 1, radius in .x.
        let p = mk(EmitterShapeDesc::Sphere { radius: 2.5 });
        assert_eq!(p.shape_kind, ShapeKind::Sphere as u32);
        assert_eq!(p.shape_params, [2.5, 0.0, 0.0, 0.0]);

        // Hemisphere -> kind 2, radius in .x.
        let p = mk(EmitterShapeDesc::Hemisphere { radius: 3.0 });
        assert_eq!(p.shape_kind, ShapeKind::Hemisphere as u32);
        assert_eq!(p.shape_params, [3.0, 0.0, 0.0, 0.0]);

        // Cone -> kind 3, (angle, radius) in .xy; length is intentionally dropped
        // (the CPU samples the base disk only).
        let p = mk(EmitterShapeDesc::Cone {
            angle: 0.5,
            radius: 1.5,
            length: 9.0,
        });
        assert_eq!(p.shape_kind, ShapeKind::Cone as u32);
        assert_eq!(p.shape_params, [0.5, 1.5, 0.0, 0.0]);

        // Box -> kind 4, half_extents in .xyz.
        let p = mk(EmitterShapeDesc::Box {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        });
        assert_eq!(p.shape_kind, ShapeKind::Box as u32);
        assert_eq!(p.shape_params, [1.0, 2.0, 3.0, 0.0]);

        // 2D-only shapes fall back to Point on the GPU.
        let p = mk(EmitterShapeDesc::Circle { radius: 1.0 });
        assert_eq!(p.shape_kind, ShapeKind::Point as u32);

        // MeshSurface maps to its own kind; the triangle count starts at 0 (the
        // dispatch path overwrites it after resolving + binding the mesh buffer),
        // so the kernel falls back to Point until then (CPU no-data parity).
        let p = mk(EmitterShapeDesc::MeshSurface {
            mesh: acacia_core::AssetRef::new(acacia_core::AssetId::new()),
        });
        assert_eq!(p.shape_kind, ShapeKind::MeshSurface as u32);
        assert_eq!(p.mesh_triangle_count, 0);
    }

    #[test]
    fn sim_params_from_effect_pulls_modifier_fields() {
        let effect = ParticleEffect {
            speed_range: (1.0, 4.0),
            lifetime_range: (2.0, 3.0),
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::new(0.0, -9.81, 0.0),
                },
                ModifierDesc::LinearDrag { drag: 0.25 },
                ModifierDesc::Noise {
                    frequency: 2.0,
                    amplitude: 5.0,
                    octaves: 4,
                    scroll_speed: 0.5,
                },
            ],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &effect,
            1000,
            12,
            0.016,
            1.5,
            1.484,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
            42,
        );
        assert_eq!(p.capacity, 1000);
        assert_eq!(p.spawn_count, 12);
        assert_eq!(p.emitter_position, [1.0, 2.0, 3.0]);
        assert_eq!(p.speed_lifetime_range, [1.0, 4.0, 2.0, 3.0]);
        assert_eq!(p.gravity, [0.0, -9.81, 0.0]);
        assert_eq!(p.drag, 0.25);
        assert_eq!(p.noise_frequency, 2.0);
        assert_eq!(p.noise_octaves, 4);
        // No InheritVelocity modifier -> both factors are 0.0 (CPU parity: no
        // emitter velocity is inherited).
        assert_eq!(p.inherit_initial_factor, 0.0);
        assert_eq!(p.inherit_current_factor, 0.0);
    }

    #[test]
    fn sim_params_from_effect_sanitizes_non_finite_ranges() {
        // Malformed `speed_range`/`lifetime_range` asset data must never reach
        // the GPU spawn shader as NaN/inf (the shader's `rand_range` has no
        // finiteness guard, which would smear NaN velocity/position and produce
        // a NaN lifetime). Valid ranges are unaffected (see the assertion in
        // `sim_params_from_effect_pulls_modifier_fields`).
        let effect = ParticleEffect {
            speed_range: (f32::NAN, f32::INFINITY),
            lifetime_range: (f32::NEG_INFINITY, f32::NAN),
            ..Default::default()
        };
        let p = SimParams::from_effect(&effect, 100, 4, 0.016, 0.0, 0.0, Vec3::ZERO, Vec3::ZERO, 0);
        assert!(
            p.speed_lifetime_range.iter().all(|v| v.is_finite()),
            "non-finite range leaked into SimParams: {:?}",
            p.speed_lifetime_range
        );
        // Lifetime endpoints (indices 2, 3) are also coerced non-negative.
        assert!(p.speed_lifetime_range[2] >= 0.0);
        assert!(p.speed_lifetime_range[3] >= 0.0);
    }

    #[test]
    fn sim_params_inherit_factors_split_by_mode() {
        use crate::effect::InheritModeDesc;
        // `Initial` populates the spawn-kernel factor only.
        let initial = ParticleEffect {
            modifiers: vec![ModifierDesc::InheritVelocity {
                factor: 0.5,
                mode: InheritModeDesc::Initial,
            }],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &initial,
            100,
            0,
            0.016,
            0.0,
            0.0,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 10.0),
            0,
        );
        assert_eq!(p.inherit_initial_factor, 0.5);
        assert_eq!(p.inherit_current_factor, 0.0);

        // `Current` populates the sim-kernel factor only.
        let current = ParticleEffect {
            modifiers: vec![ModifierDesc::InheritVelocity {
                factor: 0.25,
                mode: InheritModeDesc::Current,
            }],
            ..Default::default()
        };
        let p = SimParams::from_effect(
            &current,
            100,
            0,
            0.016,
            0.0,
            0.0,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 10.0),
            0,
        );
        assert_eq!(p.inherit_initial_factor, 0.0);
        assert_eq!(p.inherit_current_factor, 0.25);
    }

    #[test]
    fn sim_params_spawn_seed_folds_elapsed_prev() {
        // The GPU spawn seed must decorrelate across frames (S2): the same
        // emitter seed at two different `elapsed_prev` values yields different
        // `spawn_base_seed`s, but a fixed (seed, elapsed_prev) replays identically.
        let effect = ParticleEffect::default();
        let mk = |elapsed_prev: f32, elapsed: f32| {
            SimParams::from_effect(
                &effect,
                100,
                4,
                0.016,
                elapsed,
                elapsed_prev,
                Vec3::ZERO,
                Vec3::ZERO,
                0xDEAD_BEEF,
            )
            .spawn_base_seed
        };
        // Two consecutive frames (elapsed_prev differs by one 16 ms step).
        let frame0 = mk(0.0, 0.016);
        let frame1 = mk(0.016, 0.032);
        assert_ne!(
            frame0, frame1,
            "consecutive frames must derive distinct spawn seeds (no banding)"
        );
        // Determinism: same (seed, elapsed_prev) -> identical seed.
        assert_eq!(frame1, mk(0.016, 0.032), "spawn seed must be deterministic");
        // Sub-millisecond steps still decorrelate (microsecond resolution).
        let sub_a = mk(0.0001, 0.0002);
        let sub_b = mk(0.0002, 0.0003);
        assert_ne!(
            sub_a, sub_b,
            "sub-millisecond consecutive frames must still decorrelate (us resolution)"
        );
    }

    // -- GpuParticleState budget bookkeeping (no GPU needed) --

    #[test]
    fn budget_state_reflects_used_and_pool() {
        let state = GpuParticleState::new(1 << 20);
        let bs = state.budget_state();
        assert_eq!(bs.budget_bytes, 1 << 20);
        assert_eq!(bs.used_bytes, 0);
        assert_eq!(bs.reclaimable_bytes, 0);
        assert_eq!(state.emitter_count(), 0);
    }

    #[test]
    fn release_unknown_emitter_is_false() {
        let mut state = GpuParticleState::new(1 << 20);
        assert!(!state.release_emitter(Entity::new(7, 0)));
    }

    // -- naga parse test: the WGSL kernels compile-check without a GPU --

    /// Minimal in-memory source provider so the preprocessor can resolve the
    /// `#import "vfx/particle_common.wgsl"` line in each kernel.
    fn shader_provider() -> acacia_shader::InMemorySourceProvider {
        let mut p = acacia_shader::InMemorySourceProvider::new();
        p.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
        p
    }

    /// Preprocess a kernel for a given define set and parse it with naga. Panics
    /// with the naga diagnostic if either step fails.
    fn parse_kernel(name: &str, src: &str, defines: &BTreeSet<String>) {
        let provider = shader_provider();
        let out = acacia_shader::preprocess(name, src, defines, &provider)
            .unwrap_or_else(|e| panic!("preprocess {name} failed: {e}"));
        if let Err(e) = naga::front::wgsl::parse_str(&out.wgsl) {
            panic!("naga parse {name} failed:\n{}", e.emit_to_string(&out.wgsl));
        }
    }

    #[test]
    fn wgsl_spawn_kernel_parses() {
        parse_kernel(
            "vfx/particle_spawn.wgsl",
            PARTICLE_SPAWN_SRC,
            &BTreeSet::new(),
        );
    }

    /// The WGSL `SimParams` layout MUST stay byte-identical to the Rust struct: a
    /// silent divergence corrupts every uniform read (wrong spawn positions/sim
    /// params). naga reports the actual std140 offsets it computes for the shared
    /// shader; we assert the total size and the offsets the Rust `#[repr(C)]`
    /// layout pins, focusing on the shape fields this commit added (the vec3<u32>
    /// vs three-scalar padding trap that inflates the struct to 160 if wrong).
    #[test]
    fn wgsl_sim_params_layout_matches_rust() {
        let module =
            naga::front::wgsl::parse_str(PARTICLE_COMMON_SRC).expect("particle_common.wgsl parses");
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("layout particle_common.wgsl");

        let (handle, ty) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("SimParams"))
            .expect("SimParams struct present in WGSL");

        // Total size must match the Rust struct byte-for-byte.
        let layout = layouter[handle];
        assert_eq!(
            layout.size as usize,
            std::mem::size_of::<SimParams>(),
            "WGSL SimParams size must equal the Rust SimParams size"
        );
        assert_eq!(layout.size, 176, "WGSL SimParams must be 176 bytes");

        let naga::TypeInner::Struct { members, .. } = &ty.inner else {
            panic!("SimParams must be a struct");
        };
        let offset_of = |name: &str| {
            members
                .iter()
                .find(|m| m.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("WGSL SimParams missing field {name}"))
                .offset
        };
        // The fields the Rust `#[repr(C)]` comments pin (the load-bearing ones).
        assert_eq!(offset_of("emitter_position"), 16);
        assert_eq!(offset_of("speed_lifetime_range"), 48);
        assert_eq!(offset_of("inherit_initial_factor"), 104);
        assert_eq!(offset_of("inherit_current_factor"), 108);
        // The shape fields: the vec4 lands at 112; the kind at 128; the mesh
        // triangle count at 132 (the former first pad scalar), with two scalar
        // pads after it — still NOT a 16-aligned vec/array that would inflate the
        // struct past 144.
        assert_eq!(offset_of("shape_params"), 112);
        assert_eq!(offset_of("shape_kind"), 128);
        assert_eq!(offset_of("mesh_triangle_count"), 132);
        assert_eq!(offset_of("_pad_shape_0"), 136);
        // The spawn-time start fields: the vec4 color lands at the next 16-aligned
        // offset 144; start_size/rotation follow at 160/164, with two scalar pads
        // rounding the struct to 176 (NOT a vec2 that would re-align past 176).
        assert_eq!(offset_of("start_color"), 144);
        assert_eq!(offset_of("start_size"), 160);
        assert_eq!(offset_of("start_rotation"), 164);
        assert_eq!(offset_of("_pad_start_0"), 168);
    }

    /// The WGSL `OverLifetimeLuts` uniform layout MUST stay byte-identical to the
    /// Rust [`OverLifetimeLuts`] struct: a divergence corrupts every LUT sample
    /// (wrong over-lifetime color/size/force/...). naga reports the std140 offsets
    /// it computes for the shared shader; assert the total size and each array
    /// member offset the Rust `#[repr(C)]` layout pins.
    #[test]
    fn wgsl_over_lifetime_luts_layout_matches_rust() {
        let module =
            naga::front::wgsl::parse_str(PARTICLE_COMMON_SRC).expect("particle_common.wgsl parses");
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("layout particle_common.wgsl");

        let (handle, ty) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("OverLifetimeLuts"))
            .expect("OverLifetimeLuts struct present in WGSL");

        let layout = layouter[handle];
        assert_eq!(
            layout.size as usize,
            std::mem::size_of::<OverLifetimeLuts>(),
            "WGSL OverLifetimeLuts size must equal the Rust struct size"
        );
        assert_eq!(layout.size, 896, "WGSL OverLifetimeLuts must be 896 bytes");

        let naga::TypeInner::Struct { members, .. } = &ty.inner else {
            panic!("OverLifetimeLuts must be a struct");
        };
        let offset_of = |name: &str| {
            members
                .iter()
                .find(|m| m.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("WGSL OverLifetimeLuts missing field {name}"))
                .offset
        };
        // Three vec4-per-tap tables (256 bytes each), then two scalar tables
        // packed 4-taps-per-vec4 (64 bytes each).
        assert_eq!(offset_of("color"), 0);
        assert_eq!(offset_of("force"), 256);
        assert_eq!(offset_of("velocity"), 512);
        assert_eq!(offset_of("size"), 768);
        assert_eq!(offset_of("rotation"), 832);
    }

    #[test]
    fn wgsl_compact_kernel_parses() {
        parse_kernel(
            "vfx/particle_compact.wgsl",
            PARTICLE_COMPACT_SRC,
            &BTreeSet::new(),
        );
    }

    #[test]
    fn wgsl_sim_base_variant_parses() {
        // No MOD_* defines: the base age+integrate variant.
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &BTreeSet::new());
    }

    #[test]
    fn wgsl_sim_all_modifier_variants_parse() {
        // Every modifier block enabled at once is the densest variant; if it
        // parses, each individual block does too.
        let defines: BTreeSet<String> = [
            variant::MOD_GRAVITY,
            variant::MOD_FORCE_OVER_LIFETIME,
            variant::MOD_VELOCITY_OVER_LIFETIME,
            variant::MOD_DRAG,
            variant::MOD_NOISE,
            variant::MOD_LIMIT_VELOCITY,
            variant::MOD_INHERIT_VELOCITY,
            variant::MOD_COLOR_OVER_LIFETIME,
            variant::MOD_SIZE_OVER_LIFETIME,
            variant::MOD_ROTATION_OVER_LIFETIME,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &defines);
    }

    #[test]
    fn wgsl_sim_variant_key_drives_a_parsing_variant() {
        // A realistic effect's variant key preprocesses + parses end to end.
        let effect = ParticleEffect {
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::Y,
                },
                ModifierDesc::LinearDrag { drag: 0.1 },
            ],
            ..Default::default()
        };
        let key = ParticleVariantKey::from_modifiers(&effect.modifiers);
        parse_kernel("vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, key.defines());
    }
}
