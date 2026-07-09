use super::Animation2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Animation2dCommand) {
    match cmd {
        Animation2dCommand::Play { entity, animation } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_play(world, entity, animation);
            }
        }
        Animation2dCommand::Pause { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_pause(world, entity);
            }
        }
        Animation2dCommand::Resume { entity } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_resume(world, entity);
            }
        }
        Animation2dCommand::SetSpeed { entity, speed } => {
            if world.is_alive(entity) {
                crate::ffi::animator2d::write_speed(world, entity, speed);
            }
        }
    }
}
