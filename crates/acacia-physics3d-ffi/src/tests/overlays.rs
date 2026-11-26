use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

use acacia_scripting_core::types::FfiRigidbody3D;

fn sample_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
    FfiRigidbody3D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        freeze_rotation: acacia_scripting_core::types::FfiBVec3 { x: 0, y: 0, z: 0 },
        freeze_position: acacia_scripting_core::types::FfiBVec3 { x: 0, y: 0, z: 0 },
        body_type: acacia_scripting_core::types::FfiBodyType3D::DYNAMIC,
        ccd_enabled: 0,
        has_mass_override: 0,
    }
}

#[test]
fn overlay_rigidbody_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(11, 1);
    let rb = sample_rigidbody(3.5);
    overlay_record_rigidbody(entity, rb);

    assert_eq!(overlay_get_rigidbody(entity), Some(rb));
    end_script_overlay();
}

#[test]
fn overlay_begin_end_clears_rigidbody() {
    let entity = Entity::new(12, 1);
    begin_script_overlay();
    overlay_record_rigidbody(entity, sample_rigidbody(1.0));
    assert!(overlay_get_rigidbody(entity).is_some());
    end_script_overlay();
    assert!(
        overlay_get_rigidbody(entity).is_none(),
        "end_script_overlay must clear pending rigidbody writes"
    );

    begin_script_overlay();
    overlay_record_rigidbody(entity, sample_rigidbody(1.0));
    begin_script_overlay();
    assert!(
        overlay_get_rigidbody(entity).is_none(),
        "begin_script_overlay must clear any prior pending rigidbody writes"
    );
    end_script_overlay();
}

#[test]
fn overlay_rigidbody_isolates_entities() {
    begin_script_overlay();
    let a = Entity::new(13, 1);
    let b = Entity::new(14, 1);
    overlay_record_rigidbody(a, sample_rigidbody(2.0));
    assert!(overlay_get_rigidbody(a).is_some());
    assert!(
        overlay_get_rigidbody(b).is_none(),
        "writing rigidbody for A must not create a pending entry for B"
    );
    end_script_overlay();
}

#[test]
fn joint_removal_is_distinct_from_no_pending_write_and_clears_with_scope() {
    use acacia_scripting_core::types::{FfiJoint, FfiJointType3D};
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
