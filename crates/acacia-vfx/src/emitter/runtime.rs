const fn default_true() -> bool {
    true
}

#[cfg(feature = "particles3d")]
define_emitter! {
    /// Owns its particles and runs in the 3D particle phases.
    ParticleSystem3D, Vec3, "3D",
    shadow = ParticleSystem3DAuthored = "ParticleSystem3DAuthored"
}

#[cfg(feature = "particles3d")]
define_emitter_simulation!(ParticleSystem3D, Vec3, Quat);

#[cfg(feature = "particles3d")]
define_emitter_sub_emitters!(ParticleSystem3D, Vec3);

#[cfg(feature = "particles2d")]
define_emitter! {
    /// Owns its particles and runs in the 2D particle phases.
    ParticleSystem2D, Vec2, "2D",
    shadow = ParticleSystem2DAuthored = "ParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
define_emitter_simulation!(ParticleSystem2D, Vec2, f32);

#[cfg(feature = "particles2d")]
define_emitter_sub_emitters!(ParticleSystem2D, Vec2);
