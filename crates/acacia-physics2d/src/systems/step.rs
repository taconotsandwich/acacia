//! Drain force buffer, route per-world, step every world at the validated dt.
//! Skipped when `Physics2DConfig.simulation_mode == Script`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::Active;
use hashbrown::HashMap;

use crate::components::{Rigidbody2D, World2DId};
use crate::resources::{ForceBuffer2D, Physics2DConfig, PhysicsWorlds2D, SimulationMode};

pub fn physics_step_2d(
    mut worlds: ResMut<PhysicsWorlds2D>,
    config: Res<Physics2DConfig>,
    mut forces: ResMut<ForceBuffer2D>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
) {
    if config.simulation_mode == SimulationMode::Script {
        return;
    }
    let validated = config.validated();
    let routing: HashMap<Entity, World2DId> = bodies.iter().map(|(e, rb)| (e, rb.world)).collect();
    for entry in forces.drain() {
        let entity = entry.entity();
        if let Some(wid) = routing.get(&entity) {
            if let Some(w) = worlds.get_mut(*wid) {
                w.apply_force_entry(&entry);
            }
        }
    }
    worlds.step_all(validated.fixed_timestep);
}
