use acacia_core::Entity;
use acacia_physics2d::Joint2D;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value};

const JOINT_OVERLAY_KEY: &str = "acacia.joint2d";

pub fn overlay_record_joint(entity: Entity, joint: Joint2D) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, Some(joint));
}

pub fn overlay_record_joint_removed(entity: Entity) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, None::<Joint2D>);
}

pub fn overlay_get_joint(entity: Entity) -> Option<Option<Joint2D>> {
    overlay_get_value(entity, JOINT_OVERLAY_KEY)
}
