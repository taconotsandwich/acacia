/// Result of [`ParticleSystem3D::gpu_spawn_step`] (and the 2D analogue): the
/// CPU-computed inputs the GPU spawn/simulate kernels need this frame.
///
/// Bundles the spawn count with the emitter transform/velocity and timeline so
/// the orchestrator can fill the GPU `SimParams` uniform without re-reading the
/// emitter's private runtime state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuSpawnStep<V> {
    /// Particles the GPU spawn kernel should emit this frame (pre-clamped to the
    /// LOD/global budget; the caller still clamps to GPU free slots).
    pub spawn_count: u32,
    /// Emitter world position this frame (spawn origin).
    pub world_pos: V,
    /// Emitter velocity this frame (for inherited-velocity).
    pub world_vel: V,
    /// Total seconds the emitter has been alive AFTER this step's `dt`
    /// (`elapsed_now`). Drives time-scrolling noise (matches the CPU
    /// `ModifierContext.elapsed`).
    pub elapsed: f32,
    /// Total seconds the emitter had been alive BEFORE this step's `dt`
    /// (`elapsed_prev`). Folded into the per-frame spawn RNG stream so
    /// consecutive frames draw distinct spawn randomness, mirroring the CPU
    /// `Rng::new(seed + elapsed_to_stream(elapsed_prev))`.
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
define_emitter_simulation! {
    ParticleSystem3D, Vec3,
    shape_method = to_shape_3d,
    modifiers_method = modifiers_3d,
    sampler = crate::simulate::sample_shape_3d,
    mesh = crate::shape::MeshSampleData
}

#[cfg(feature = "particles3d")]
define_emitter_sub_emitters! {
    ParticleSystem3D, Vec3,
    shape_method = to_shape_3d,
    modifiers_method = modifiers_3d,
    sampler = crate::simulate::sample_shape_3d,
    mesh = crate::shape::MeshSampleData,
    rotate_from_dir = crate::sub_emitter::rotate_from_dir_3d
}

#[cfg(feature = "particles2d")]
define_emitter! {
    /// Owns a [`ParticleBuffer<Vec2>`] and runs in the 2D particle phases.
    ParticleSystem2D, Vec2, "2D",
    shadow = ParticleSystem2DAuthored = "ParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
define_emitter_simulation! {
    ParticleSystem2D, Vec2,
    shape_method = to_shape_2d,
    modifiers_method = modifiers_2d,
    sampler = crate::simulate::sample_shape_2d,
    mesh = ()
}

#[cfg(feature = "particles2d")]
define_emitter_sub_emitters! {
    ParticleSystem2D, Vec2,
    shape_method = to_shape_2d,
    modifiers_method = modifiers_2d,
    sampler = crate::simulate::sample_shape_2d,
    mesh = (),
    rotate_from_dir = crate::sub_emitter::rotate_from_dir_2d
}

// Marker impls so emitter buffers/effects can satisfy resource bounds in later
// units if needed; the components themselves are registered via the `Component`
// derive above.
const _: () = {
    fn _assert_resource<T: Resource>() {}
    fn _check() {
        _assert_resource::<ParticleEffect>();
    }
};
