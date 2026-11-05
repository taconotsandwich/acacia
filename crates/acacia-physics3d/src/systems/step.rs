use acacia_ecs::FixedTimestep;
use acacia_ecs::system::param::{Res, ResMut};

use crate::resources::{ForceBuffer3D, PhysicsConfig3D, PhysicsWorld3D};

pub fn physics_step(
    mut physics_world: ResMut<PhysicsWorld3D>,
    config: Res<PhysicsConfig3D>,
    mut force_buffer: ResMut<ForceBuffer3D>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    for entry in force_buffer.drain_entries() {
        physics_world.apply_force_entry(&entry);
    }

    let mut step_config = (*config).clone();
    step_config.fixed_timestep = config.fixed_update_delta(fixed_timestep.as_deref());
    physics_world.step(&step_config);
}

#[cfg(test)]
#[path = "../tests/systems/step/mod.rs"]
mod tests;
