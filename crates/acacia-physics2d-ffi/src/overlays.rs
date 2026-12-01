use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

use crate::ffi_types::FfiRigidbody2D;

pub fn overlay_record_rigidbody_2d(entity: Entity, value: FfiRigidbody2D) {
    overlay_record_value(entity, "acacia.rigidbody2d", value);
}

pub fn overlay_get_rigidbody_2d(entity: Entity) -> Option<FfiRigidbody2D> {
    overlay_get_value(entity, "acacia.rigidbody2d")
}
