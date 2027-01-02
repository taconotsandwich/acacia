use crate::overlays::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_physics3d::{Joint3D, JointKind3D};
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

fn pending_joint(entity: Entity) -> Option<Option<Joint3D>> {
    overlay_observe_joint(entity, |pending| pending.map(|joint| joint.cloned()))
}

#[test]
fn joint_removal_is_distinct_from_no_pending_write_and_clears_with_scope() {
    let joint = Joint3D::default()
        .with_body_b(Entity::new(45, 1))
        .with_kind(JointKind3D::Rope {
            min_distance: 0.5,
            max_distance: 2.0,
        });
    let entity = Entity::new(44, 1);
    begin_script_overlay();
    assert_eq!(pending_joint(entity), None);
    overlay_record_joint_removed(entity);
    assert_eq!(pending_joint(entity), Some(None));
    overlay_record_joint(entity, joint.clone());
    assert_eq!(pending_joint(entity), Some(Some(joint)));
    begin_script_overlay();
    assert_eq!(pending_joint(entity), None);
    overlay_record_joint_removed(entity);
    end_script_overlay();
    assert_eq!(pending_joint(entity), None);
}
