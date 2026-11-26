use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingRigidbody2D {
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub mass_override: f32,
    pub world_id: u32,
    pub freeze_position_x: u8,
    pub freeze_position_y: u8,
    pub body_type: u8,
    pub freeze_rotation: u8,
    pub ccd_enabled: u8,
    pub has_mass_override: u8,
    pub interpolation: u8,
}

pub fn overlay_record_rigidbody_2d(entity: Entity, value: PendingRigidbody2D) {
    overlay_record_value(entity, "acacia.rigidbody2d", value);
}

pub fn overlay_get_rigidbody_2d(entity: Entity) -> Option<PendingRigidbody2D> {
    overlay_get_value(entity, "acacia.rigidbody2d")
}
