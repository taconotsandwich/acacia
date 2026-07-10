use super::DomainCommand;

pub(super) fn apply_domain_command(world: &mut acacia_ecs::World, cmd: DomainCommand) {
    let _ = world;
    match cmd {
        #[cfg(feature = "acacia-render3d")]
        DomainCommand::Render3d(cmd) => super::render3d::apply(world, cmd),
        #[cfg(feature = "acacia-render2d")]
        DomainCommand::Render2d(cmd) => super::render2d::apply(world, cmd),
        #[cfg(feature = "acacia-physics3d")]
        DomainCommand::Joint(cmd) => super::joints::apply(world, cmd),
        #[cfg(feature = "acacia-physics3d")]
        DomainCommand::Physics3d(cmd) => super::physics3d::apply(world, cmd),
        #[cfg(feature = "acacia-physics2d")]
        DomainCommand::Physics2d(cmd) => super::physics2d::apply(world, cmd),
        #[cfg(feature = "acacia-animation")]
        DomainCommand::Animation(cmd) => super::animation::apply(world, cmd),
        #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
        DomainCommand::Animation2d(cmd) => super::animation2d::apply(world, cmd),
    }
}
