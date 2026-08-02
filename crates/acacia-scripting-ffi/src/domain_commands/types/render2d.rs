use acacia_core::Entity;
use acacia_scripting_core::FfiLight2D;
use glam::Vec2;

#[derive(Debug)]
pub enum Render2dCommand {
    SetLight2D { entity: Entity, data: FfiLight2D },
    SetShadowCaster2D { entity: Entity, shape: Vec<Vec2> },
}
