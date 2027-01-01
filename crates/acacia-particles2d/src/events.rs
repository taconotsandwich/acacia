use acacia_core::{Entity, Vector2};
use acacia_ecs::Event;

acacia_vfx::define_particle_events! {
    vec = Vector2,
    dim = "2D",
    death = ParticleDeathEvent2D,
    collision = ParticleCollisionEvent2D,
    finished = ParticleSystemFinishedEvent2D,
    events = ParticleEvents2D
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
