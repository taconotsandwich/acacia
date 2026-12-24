//! `AppPhysicsExt2D` — extension trait on `acacia_app::App` providing
//! `physics_2d_simulate(dt)`. Used in netcode lockstep / rollback when
//! `PhysicsSettings2D.simulation_mode == Script`.

use acacia_core::Entity;
use hashbrown::HashMap;

use crate::components::WorldId2D;
use crate::resources::{ForceBuffer2D, ForceEntry2D, PhysicsSettings2D, PhysicsWorlds2D, SimulationMode2D};
use crate::systems;

pub trait AppPhysicsExt2D {
    /// Step every 2D physics world by `dt`. Runs cleanup → sync → step (at
    /// dt) → writeback. Use in netcode lockstep / rollback where
    /// `PhysicsSettings2D.simulation_mode == Script`.
    ///
    /// If called while `simulation_mode == FixedUpdate`, logs a warning and
    /// does nothing — calling alongside the scheduler-driven step would
    /// double-step every world.
    fn physics_2d_simulate(&mut self, dt: f32);
}

impl AppPhysicsExt2D for acacia_app::App {
    fn physics_2d_simulate(&mut self, dt: f32) {
        let mode = self.world.resource::<PhysicsSettings2D>().simulation_mode;
        if mode != SimulationMode2D::Script {
            tracing::warn!(
                "App::physics_2d_simulate called with simulation_mode != Script; \
                 ignoring to avoid double-stepping with the engine driver"
            );
            return;
        }

        systems::cleanup::cleanup_2d_exclusive(&mut self.world);
        systems::sync::sync_2d_exclusive(&mut self.world);

        let routing: HashMap<Entity, WorldId2D> = systems::sync::collect_world_ids(&self.world);
        let entries: Vec<ForceEntry2D> = self.world.resource_mut::<ForceBuffer2D>().drain();
        {
            let mut worlds = self.world.resource_mut::<PhysicsWorlds2D>();
            for entry in entries {
                if let Some(wid) = routing.get(&entry.entity())
                    && let Some(w) = worlds.get_mut(*wid)
                {
                    w.apply_force_entry(&entry);
                }
            }
            worlds.step_all(dt);
        }

        systems::writeback::writeback_2d_exclusive(&mut self.world);
        systems::publish::publish_2d_exclusive(&mut self.world);
    }
}
