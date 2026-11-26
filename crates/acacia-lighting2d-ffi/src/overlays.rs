use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};
use acacia_scripting_core::types::FfiLight2D;
use glam::Vec2;

pub fn overlay_record_light2d(entity: Entity, value: FfiLight2D) {
    overlay_record_value(entity, "acacia.light2d", value);
}

pub fn overlay_get_light2d(entity: Entity) -> Option<FfiLight2D> {
    overlay_get_value(entity, "acacia.light2d")
}

pub fn overlay_record_shadow_caster2d(entity: Entity, value: Vec<Vec2>) {
    overlay_record_value(entity, "acacia.shadow_caster2d", value);
}

pub fn overlay_get_shadow_caster2d(entity: Entity) -> Option<Vec<Vec2>> {
    overlay_get_value(entity, "acacia.shadow_caster2d")
}
