use acacia_core::{Entity, Vector2};
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

pub fn overlay_record_shadow_caster(entity: Entity, value: Vec<Vector2>) {
    overlay_record_value(entity, "acacia.shadow_caster2d", value);
}

pub fn overlay_get_shadow_caster(entity: Entity) -> Option<Vec<Vector2>> {
    overlay_get_value(entity, "acacia.shadow_caster2d")
}
