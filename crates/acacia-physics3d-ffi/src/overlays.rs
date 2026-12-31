use acacia_core::Entity;
use acacia_physics3d::Joint3D;
use acacia_scripting_core::script_commands::{overlay_observe_value, overlay_record_value};

const JOINT_OVERLAY_KEY: &str = "acacia.joint3d";

pub fn overlay_record_joint(entity: Entity, joint: Joint3D) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, Some(joint));
}

pub fn overlay_record_joint_removed(entity: Entity) {
    overlay_record_value(entity, JOINT_OVERLAY_KEY, None::<Joint3D>);
}

/// Run `observe` on the script's pending write of the joint: `None` without one,
/// `Some(None)` when the script removed it.
pub fn overlay_observe_joint<T>(entity: Entity, observe: impl FnOnce(Option<Option<&Joint3D>>) -> T) -> T {
    overlay_observe_value(entity, JOINT_OVERLAY_KEY, |pending: Option<&Option<Joint3D>>| {
        observe(pending.map(Option::as_ref))
    })
}
