use std::cell::RefCell;

#[cfg(feature = "acacia-animation")]
#[path = "domain_commands/animation.rs"]
mod animation;
#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
#[path = "domain_commands/animation2d.rs"]
mod animation2d;
#[cfg(feature = "acacia-physics3d")]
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

#[path = "domain_commands/apply.rs"]
mod apply;
mod types;

#[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
pub use types::Animation2dCommand;
#[cfg(feature = "acacia-animation")]
pub use types::AnimationCommand;
pub use types::DomainCommand;
#[cfg(feature = "acacia-physics3d")]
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

pub fn clear_domain_commands() {
    COMMANDS.with(|commands| commands.borrow_mut().clear());
}

/// Apply domain commands to the world.
pub fn apply_domain_commands(world: &mut acacia_ecs::World, commands: Vec<DomainCommand>) {
    for cmd in commands {
        apply::apply_domain_command(world, cmd);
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

#[cfg(test)]
mod source_tests {
    #[test]
    fn domain_command_dispatch_is_split_from_queue_api() {
        let domain_src = include_str!("domain_commands.rs");
        let apply_src = include_str!("domain_commands/apply.rs");

        assert!(
            domain_src.contains("apply::apply_domain_command(world, cmd);"),
            "domain command queue API must delegate command dispatch"
        );
        assert!(
            !domain_src.contains(&format!("{}{}", "DomainCommand::", "Render3d(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Render2d(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Physics3d(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Physics2d(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Joint(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Animation(cmd)"))
                && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Animation2d(cmd)")),
            "domain command queue API must not own package-specific dispatch arms"
        );
        for token in [
            format!("{}{}", "DomainCommand::", "Render3d(cmd)"),
            format!("{}{}", "DomainCommand::", "Render2d(cmd)"),
            format!("{}{}", "DomainCommand::", "Physics3d(cmd)"),
            format!("{}{}", "DomainCommand::", "Physics2d(cmd)"),
            format!("{}{}", "DomainCommand::", "Joint(cmd)"),
            format!("{}{}", "DomainCommand::", "Animation(cmd)"),
            format!("{}{}", "DomainCommand::", "Animation2d(cmd)"),
        ] {
            assert!(
                apply_src.contains(&token),
                "domain command dispatch module must own `{token}`"
            );
        }
    }
}
