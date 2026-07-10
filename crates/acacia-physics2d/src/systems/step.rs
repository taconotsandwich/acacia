//! Drain force buffer, route per-world, step every world at the validated dt.
//! Skipped when `Physics2DConfig.simulation_mode == Script`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};

use crate::components::Rigidbody2D;
use crate::resources::{
    ForceBuffer2D, Physics2DConfig, Physics2DRoutingCache, PhysicsWorlds2D, SimulationMode,
};

pub fn physics_step_2d(
    mut worlds: ResMut<PhysicsWorlds2D>,
    config: Res<Physics2DConfig>,
    mut forces: ResMut<ForceBuffer2D>,
    mut routing: ResMut<Physics2DRoutingCache>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    if config.simulation_mode == SimulationMode::Script {
        return;
    }
    let validated = config.validated();
    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, rb.world)));
    for entry in forces.drain_entries() {
        let entity = entry.entity();
        if let Some(wid) = routing.body_world.get(&entity) {
            if let Some(w) = worlds.get_mut(*wid) {
                w.apply_force_entry(&entry);
            }
        }
    }
    worlds.step_all(validated.fixed_update_delta(fixed_timestep.as_deref()));
}
