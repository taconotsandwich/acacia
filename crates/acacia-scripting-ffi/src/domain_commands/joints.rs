use super::DomainCommand;

#[allow(unreachable_patterns)]
pub(super) fn apply(world: &mut acacia_ecs::World, cmd: DomainCommand) -> Option<DomainCommand> {
    match cmd {
        DomainCommand::SetJoint { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::joints::write_joint(world, entity, data);
            }
            None
        }
        DomainCommand::RemoveJoint { entity } => {
            if world.is_alive(entity) {
                crate::ffi::joints::remove_joint(world, entity);
            }
            None
        }
        other => Some(other),
    }
}
