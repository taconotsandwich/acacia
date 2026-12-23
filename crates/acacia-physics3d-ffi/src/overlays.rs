use crate::ffi_types::FfiJoint;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

pub fn overlay_record_joint(entity: Entity, joint: FfiJoint) {
    overlay_record_value(entity, "acacia.joint3d", Some(joint));
}

pub fn overlay_record_joint_removed(entity: Entity) {
    overlay_record_value(entity, "acacia.joint3d", None::<FfiJoint>);
}

pub fn overlay_get_joint(entity: Entity) -> Option<Option<FfiJoint>> {
    overlay_get_value(entity, "acacia.joint3d")
}
