use super::JointCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: JointCommand) {
    match cmd {
        JointCommand::SetJoint { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::joints::write_joint(world, entity, data);
            }
        }
        JointCommand::RemoveJoint { entity } => {
            if world.is_alive(entity) {
                crate::ffi::joints::remove_joint(world, entity);
            }
        }
    }
}
