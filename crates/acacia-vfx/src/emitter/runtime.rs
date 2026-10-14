/// Result of [`ParticleSystem3D::gpu_spawn_step`] (and the 2D analogue): the
/// CPU-computed inputs the GPU spawn/simulate kernels need this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuSpawnStep<V> {
    /// Particles the GPU spawn kernel should emit this frame (pre-clamped to the
    /// LOD/global budget; the caller still clamps to GPU free slots).
    pub spawn_count: u32,
    /// Emitter world position this frame (spawn origin).
    pub world_pos: V,
    /// Emitter velocity this frame (for inherited velocity).
    pub world_vel: V,
    /// Seconds simulated since playback started, after this step. Scrolls
    /// noise.
    pub elapsed: f32,
    /// Seconds simulated since playback started, before this step. Folded into
    /// the per-frame spawn seed so consecutive frames draw distinct values.
    pub elapsed_prev: f32,
    /// Deterministic RNG seed for spawn streams.
    pub seed: u64,
}

const fn default_true() -> bool {
    true
}

#[cfg(feature = "particles3d")]
define_emitter! {
    /// Owns a [`ParticleBuffer<Vec3>`] and runs in the 3D particle phases.
    ParticleSystem3D, Vec3, "3D",
    shadow = ParticleSystem3DAuthored = "ParticleSystem3DAuthored"
}

#[cfg(feature = "particles3d")]
define_emitter_simulation!(ParticleSystem3D, Vec3, Quat);

#[cfg(feature = "particles3d")]
define_emitter_sub_emitters!(ParticleSystem3D, Vec3);

#[cfg(feature = "particles2d")]
define_emitter! {
    /// Owns a [`ParticleBuffer<Vec2>`] and runs in the 2D particle phases.
    ParticleSystem2D, Vec2, "2D",
    shadow = ParticleSystem2DAuthored = "ParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
define_emitter_simulation!(ParticleSystem2D, Vec2, f32);

#[cfg(feature = "particles2d")]
define_emitter_sub_emitters!(ParticleSystem2D, Vec2);
