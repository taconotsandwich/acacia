use acacia_core::{Entity, Vector2};

#[path = "commands/apply.rs"]
mod apply;

pub(super) fn register() {
    acacia_scripting_ffi::domain_commands::register_domain_command::<Lighting2dCommand>(apply::apply);
}

#[derive(Debug)]
pub(crate) enum Lighting2dCommand {
    SetShadowCaster2D { entity: Entity, shape: Vec<Vector2> },
}
