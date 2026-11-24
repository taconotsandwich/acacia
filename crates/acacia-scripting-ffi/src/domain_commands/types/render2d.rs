use acacia_core::Entity;
use acacia_scripting_core::FfiLight2D;
use glam::Vec2;

#[path = "../render2d.rs"]
mod apply;

pub(super) fn register() {
    crate::domain_commands::register_domain_command::<Render2dCommand>(apply::apply);
}

#[derive(Debug)]
pub enum Render2dCommand {
    SetLight2D { entity: Entity, data: FfiLight2D },
    SetShadowCaster2D { entity: Entity, shape: Vec<Vec2> },
}
