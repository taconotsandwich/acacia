use acacia_ecs::FixedTimestep;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::resources::{ForceBuffer3D, PhysicsSettings3D, PhysicsWorld3D};

pub fn physics_step_3d(
    mut physics_world: ResMut<PhysicsWorld3D>,
    config: Res<PhysicsSettings3D>,
    mut force_buffer: ResMut<ForceBuffer3D>,
    fixed_timestep: Option<Res<FixedTimestep>>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim3, PhysicsPhase::Solve);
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
