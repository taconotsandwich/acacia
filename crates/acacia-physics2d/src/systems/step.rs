//! Drain force buffer, route per-world, step every world at the validated dt.
//! Skipped when `PhysicsSettings2D.simulation_mode == Script`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::components::{Rigidbody2D, WorldId2D};
use crate::resources::{ForceBuffer2D, PhysicsRoutingCache2D, PhysicsSettings2D, PhysicsWorlds2D, SimulationMode2D};

pub fn physics_step_2d(
    mut worlds: ResMut<PhysicsWorlds2D>,
    config: Res<PhysicsSettings2D>,
    mut forces: ResMut<ForceBuffer2D>,
    mut routing: ResMut<PhysicsRoutingCache2D>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    fixed_timestep: Option<Res<FixedTimestep>>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    if config.simulation_mode == SimulationMode2D::Script {
        return;
    }
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim2, PhysicsPhase::Solve);
    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, WorldId2D(rb.world_id()))));
    for entry in forces.drain_entries() {
        let entity = entry.entity();
        if let Some(wid) = routing.body_world.get(&entity)
            && let Some(w) = worlds.get_mut(*wid)
        {
            w.apply_force_entry(&entry);
        }
    }
    worlds.step_all(config.fixed_update_delta(fixed_timestep.as_deref()));
}
