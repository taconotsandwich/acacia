#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{Burst, EmitterShapeDesc, ModifierDesc};
    use crate::emitter::ParticleSystem3D;
    use acacia_core::{AssetId, Entity};
    use acacia_loader::Handle;

    /// Step the helper directly via the emitter's `simulate_step` (no World).
    fn step_3d(emitter: &mut ParticleSystem3D, effect: &ParticleEffect, dt: f32, pos: Vec3) {
        emitter.simulate_step(effect, dt, pos, |v| v);
    }

    fn point_effect(spawn_rate: f32, lifetime: f32) -> ParticleEffect {
        ParticleEffect {
            spawn_rate,
            speed_range: (0.0, 0.0),
            lifetime_range: (lifetime, lifetime),
            max_particles: 1000,
            shape: EmitterShapeDesc::Point,
            ..Default::default()
        }
    }

    include!("tests/basic.rs");
    include!("tests/budget_events.rs");
    include!("tests/collision.rs");
    include!("tests/culling.rs");
    include!("tests/random_mesh.rs");
}
