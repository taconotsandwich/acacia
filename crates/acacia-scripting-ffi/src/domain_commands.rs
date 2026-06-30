use std::cell::RefCell;

#[cfg(feature = "acacia-animation")]
#[path = "domain_commands/animation.rs"]
mod animation;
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

pub use types::DomainCommand;

thread_local! {
    static COMMANDS: RefCell<Vec<DomainCommand>> = const { RefCell::new(Vec::new()) };
}

/// Push a domain command into the buffer.
pub fn push_domain_command(cmd: DomainCommand) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd));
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
    #[allow(unused_mut, unused_variables)]
    let mut cmd = cmd;

    #[cfg(feature = "acacia-render3d")]
    {
        cmd = match render3d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-render2d")]
    {
        cmd = match render2d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "internal-physics")]
    {
        cmd = match joints::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-physics3d")]
    {
        cmd = match physics3d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-physics2d")]
    {
        cmd = match physics2d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-animation")]
    {
        cmd = match animation::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }

    let _ = cmd;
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

        push_domain_command(DomainCommand::ClearCameraOverlayStack {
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
