use std::cell::RefCell;

#[cfg(feature = "acacia-animation3d")]
#[path = "domain_commands/animation.rs"]
mod animation;
#[cfg(feature = "acacia-animation2d")]
#[path = "domain_commands/animation2d.rs"]
mod animation2d;
#[cfg(feature = "acacia-rendering2d")]
#[path = "domain_commands/render2d.rs"]
mod render2d;
#[cfg(feature = "acacia-rendering3d")]
#[path = "domain_commands/render3d.rs"]
mod render3d;

#[path = "domain_commands/apply.rs"]
mod apply;
mod types;

#[cfg(feature = "acacia-animation2d")]
pub use types::Animation2dCommand;
#[cfg(feature = "acacia-animation3d")]
pub use types::AnimationCommand;
pub use types::DomainCommand;
#[cfg(feature = "acacia-rendering2d")]
pub use types::Render2dCommand;
#[cfg(feature = "acacia-rendering3d")]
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

pub(crate) fn checkpoint() -> usize {
    COMMANDS.with(|commands| commands.borrow().len())
}

/// Bind nested dispatch effects to the outer core-command transaction so a
/// speculative callback cannot flush them or leave them for a later frame.
pub(crate) fn defer_after(checkpoint: usize) {
    let commands = COMMANDS.with(|commands| commands.borrow_mut().split_off(checkpoint));
    if !commands.is_empty() {
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            apply_domain_commands(world, commands);
        });
    }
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

#[cfg(all(test, feature = "acacia-rendering3d"))]
#[path = "tests/domain_commands/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/domain_commands/source_tests/mod.rs"]
mod source_tests;
