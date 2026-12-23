use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

#[test]
fn joint_removal_is_distinct_from_no_pending_write_and_clears_with_scope() {
    use crate::ffi_types::FfiJoint;
    use crate::ffi_types::FfiJointType3D;
    let joint = FfiJoint {
        connected_entity: 0,
        joint_type: FfiJointType3D::FIXED,
        anchor_a_x: 0.0,
        anchor_a_y: 0.0,
        anchor_a_z: 0.0,
        anchor_b_x: 0.0,
        anchor_b_y: 0.0,
        anchor_b_z: 0.0,
        axis_x: 1.0,
        axis_y: 0.0,
        axis_z: 0.0,
        min_limit: 0.0,
        max_limit: 0.0,
        stiffness: 0.0,
        damping: 0.0,
        max_force: 0.0,
        break_force: 0.0,
        break_torque: 0.0,
        enable_collision: 0,
        has_limits: 0,
        has_motor: 0,
    };
    let entity = Entity::new(44, 1);
    begin_script_overlay();
    assert_eq!(overlay_get_joint(entity), None);
    overlay_record_joint_removed(entity);
    assert_eq!(overlay_get_joint(entity), Some(None));
    overlay_record_joint(entity, joint);
    assert_eq!(overlay_get_joint(entity), Some(Some(joint)));
    begin_script_overlay();
    assert_eq!(overlay_get_joint(entity), None);
    overlay_record_joint_removed(entity);
    end_script_overlay();
    assert_eq!(overlay_get_joint(entity), None);
}
