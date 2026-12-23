use acacia_core::Entity;
use acacia_physics3d::Joint3D;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

const JOINT_OVERLAY_KEY: &str = "acacia.joint3d";

pub fn overlay_record_joint(entity: Entity, joint: Joint3D) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, Some(joint));
}

pub fn overlay_record_joint_removed(entity: Entity) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, None::<Joint3D>);
}

pub fn overlay_get_joint(entity: Entity) -> Option<Option<Joint3D>> {
    overlay_get_value(entity, JOINT_OVERLAY_KEY)
}
