//! Ownership of the agents an agent system keeps in its RVO simulation.

use acacia_core::Entity;
use hashbrown::HashSet;

use super::RvoSimulation;

/// The agents that one agent system keeps in its [`RvoSimulation`].
///
/// Each agent system marks the agents it drives this tick, and
/// [`Self::release_undriven`] removes the ones it drove last tick but not
/// this one: their component was disabled or removed, the entity went
/// inactive or was despawned, or the agent opted out of avoidance.
#[derive(Default)]
pub struct RvoAgentRegistry {
    registered: HashSet<Entity>,
    driven: HashSet<Entity>,
}

impl RvoAgentRegistry {
    /// Keep `entity` in the simulation for this tick.
    pub fn drive(&mut self, entity: Entity) {
        self.driven.insert(entity);
    }

    /// Remove every agent driven last tick but not this one, and start the
    /// next tick.
    pub fn release_undriven(&mut self, rvo: &mut RvoSimulation) {
        for entity in self.registered.difference(&self.driven) {
            rvo.remove_agent(*entity);
        }
        core::mem::swap(&mut self.registered, &mut self.driven);
        self.driven.clear();
    }
}

#[cfg(test)]
#[path = "../tests/rvo/registry/mod.rs"]
mod tests;
