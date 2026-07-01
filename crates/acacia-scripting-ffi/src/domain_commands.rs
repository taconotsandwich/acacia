use std::cell::RefCell;

#[cfg(feature = "acacia-animation")]
#[path = "domain_commands/animation.rs"]
mod animation;
#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
#[path = "domain_commands/animation2d.rs"]
mod animation2d;
#[cfg(feature = "internal-physics")]
#[path = "domain_commands/joints.rs"]
mod joints;
#[cfg(feature = "acacia-physics2d")]
#[path = "domain_commands/physics2d.rs"]
mod physics2d;
#[cfg(feature = "acacia-physics3d")]
#[path = "domain_commands/physics3d.rs"]
mod physics3d;
#[cfg(feature = "acacia-render2d")]
#[path = "domain_commands/render2d.rs"]
mod render2d;
#[cfg(feature = "acacia-render3d")]
#[path = "domain_commands/render3d.rs"]
mod render3d;

mod types;

#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
pub use types::Animation2dCommand;
#[cfg(feature = "acacia-animation")]
pub use types::AnimationCommand;
pub use types::DomainCommand;
#[cfg(feature = "internal-physics")]
pub use types::JointCommand;
#[cfg(feature = "acacia-physics2d")]
pub use types::Physics2dCommand;
#[cfg(feature = "acacia-physics3d")]
pub use types::Physics3dCommand;
#[cfg(feature = "acacia-render2d")]
pub use types::Render2dCommand;
#[cfg(feature = "acacia-render3d")]
pub use types::Render3dCommand;

thread_local! {
    static COMMANDS: RefCell<Vec<DomainCommand>> = const { RefCell::new(Vec::new()) };
}

/// Push a domain command into the buffer.
pub fn push_domain_command(cmd: impl Into<DomainCommand>) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd.into()));
}

/// Take all buffered domain commands.
pub fn take_domain_commands() -> Vec<DomainCommand> {
    COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Apply domain commands to the world.
pub fn apply_domain_commands(world: &mut acacia_ecs::World, commands: Vec<DomainCommand>) {
    for cmd in commands {
        apply_domain_command(world, cmd);
    }
}

fn apply_domain_command(world: &mut acacia_ecs::World, cmd: DomainCommand) {
    let _ = world;
    match cmd {
        #[cfg(feature = "acacia-render3d")]
        DomainCommand::Render3d(cmd) => render3d::apply(world, cmd),
        #[cfg(feature = "acacia-render2d")]
        DomainCommand::Render2d(cmd) => render2d::apply(world, cmd),
        #[cfg(feature = "internal-physics")]
        DomainCommand::Joint(cmd) => joints::apply(world, cmd),
        #[cfg(feature = "acacia-physics3d")]
        DomainCommand::Physics3d(cmd) => physics3d::apply(world, cmd),
        #[cfg(feature = "acacia-physics2d")]
        DomainCommand::Physics2d(cmd) => physics2d::apply(world, cmd),
        #[cfg(feature = "acacia-animation")]
        DomainCommand::Animation(cmd) => animation::apply(world, cmd),
        #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
        DomainCommand::Animation2d(cmd) => animation2d::apply(world, cmd),
    }
}

/// Flush all buffered domain commands.
pub fn flush_domain_commands(world: &mut acacia_ecs::World) {
    let commands = take_domain_commands();
    apply_domain_commands(world, commands);
}

#[cfg(all(test, feature = "acacia-render3d"))]
mod tests {
    use super::*;
    use acacia_core::Entity;

    #[test]
    fn taking_domain_commands_preserves_queue_capacity() {
        let _ = take_domain_commands();
        COMMANDS.with(|c| c.borrow_mut().reserve(8));
        let capacity = COMMANDS.with(|c| c.borrow().capacity());

        push_domain_command(Render3dCommand::ClearCameraOverlayStack {
            entity: Entity::new(0, 1),
        });
        let commands = take_domain_commands();

        assert_eq!(commands.len(), 1);
        COMMANDS.with(|c| {
            let commands = c.borrow();
            assert!(commands.is_empty());
            assert_eq!(commands.capacity(), capacity);
        });
    }
}
