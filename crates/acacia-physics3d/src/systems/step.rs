use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::FixedTimestep;

use crate::resources::{ForceBuffer3D, Physics3DConfig, PhysicsWorld3D};

pub fn physics_step(
    mut physics_world: ResMut<PhysicsWorld3D>,
    config: Res<Physics3DConfig>,
    mut force_buffer: ResMut<ForceBuffer3D>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    for entry in force_buffer.drain_entries() {
        physics_world.apply_force_entry(&entry);
    }

    let mut step_config = config.validated();
    step_config.fixed_timestep = config.fixed_update_delta(fixed_timestep.as_deref());
    physics_world.step(&step_config);
}

#[cfg(test)]
mod tests {
    use acacia_core::Entity;
    use glam::Vec3;

    use crate::resources::ForceBuffer3D;

    #[test]
    fn force_buffer_drained_after_step() {
        let mut buffer = ForceBuffer3D::new();
        let entity = Entity::new(1, 1);
        buffer.add_force(entity, Vec3::X);
        assert_eq!(buffer.len(), 1);

        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
    }
}
