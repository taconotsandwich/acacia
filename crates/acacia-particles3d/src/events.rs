use acacia_core::{Entity, Vector3};
use acacia_ecs::Event;

acacia_vfx::define_particle_events! {
    vec = Vector3,
    dim = "3D",
    death = ParticleDeathEvent3D,
    collision = ParticleCollisionEvent3D,
    finished = ParticleSystemFinishedEvent3D,
    events = ParticleEvents3D
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
