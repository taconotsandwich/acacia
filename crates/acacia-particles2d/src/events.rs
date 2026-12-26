use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec2;

acacia_vfx::define_particle_events! {
    vec = Vec2,
    dim = "2D",
    death = ParticleDeathEvent2D,
    collision = ParticleCollisionEvent2D,
    finished = ParticleSystemFinishedEvent2D,
    events = ParticleEvents2D
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
