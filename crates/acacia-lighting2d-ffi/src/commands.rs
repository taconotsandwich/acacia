use acacia_core::Entity;
use acacia_scripting_core::FfiLight2D;
use glam::Vec2;

#[path = "commands/apply.rs"]
mod apply;

pub(super) fn register() {
    acacia_scripting_ffi::domain_commands::register_domain_command::<Lighting2dCommand>(
        apply::apply,
    );
}

#[derive(Debug)]
pub(crate) enum Lighting2dCommand {
    SetLight2D { entity: Entity, data: FfiLight2D },
    SetShadowCaster2D { entity: Entity, shape: Vec<Vec2> },
}
