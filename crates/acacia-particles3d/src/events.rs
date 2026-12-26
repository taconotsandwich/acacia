use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;

acacia_vfx::define_particle_events! {
    vec = Vec3,
    dim = "3D",
    death = ParticleDeathEvent3D,
    collision = ParticleCollisionEvent3D,
    finished = ParticleSystemFinishedEvent3D,
    events = ParticleEvents3D
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
