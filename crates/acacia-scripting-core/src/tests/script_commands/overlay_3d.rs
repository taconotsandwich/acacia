use super::*;

#[test]
fn overlay_records_position_field_only() {
    begin_script_overlay();
    let entity = Entity::new(3, 1);
    overlay_record_position(entity, Vec3::new(1.0, 2.0, 3.0));

    let pending = overlay_get(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(pending.rotation, None, "rotation must stay unset");
    assert_eq!(pending.scale, None, "scale must stay unset");
    end_script_overlay();
}

#[test]
fn overlay_records_transform_all_fields() {
    begin_script_overlay();
    let entity = Entity::new(4, 1);
    let t = FfiTransform3D {
        position: crate::types::FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 {
            x: 5.0,
            y: 6.0,
            z: 7.0,
        },
    };
    overlay_record_transform(entity, t);

    let pending = overlay_get(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(pending.rotation, Some(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0)));
    assert_eq!(pending.scale, Some(Vec3::new(5.0, 6.0, 7.0)));
    end_script_overlay();
}

#[test]
fn overlay_3d_persists_between_callbacks_and_clears_at_packet_end() {
    let entity = Entity::new(5, 1);

    begin_script_overlay();
    overlay_record_position(entity, Vec3::new(1.0, 1.0, 1.0));
    assert!(overlay_get(entity).is_some());
    end_script_overlay();

    assert!(
        overlay_get(entity).is_none(),
        "end_script_overlay must clear pending writes"
    );

    // A subsequent callback keeps successful phase-batched transforms visible.
    begin_script_overlay();
    overlay_record_position(entity, Vec3::new(2.0, 2.0, 2.0));
    begin_script_overlay();
    assert_eq!(
        overlay_get(entity).and_then(|pending| pending.position),
        Some(Vec3::new(2.0, 2.0, 2.0)),
        "begin_script_overlay must preserve phase-batched 3D writes"
    );
    end_script_overlay();
    assert!(overlay_get(entity).is_none());
}

#[test]
fn overlay_isolates_entities() {
    begin_script_overlay();
    let a = Entity::new(6, 1);
    let b = Entity::new(7, 1);
    overlay_record_position(a, Vec3::new(9.0, 0.0, 0.0));

    assert_eq!(
        overlay_get(a).unwrap().position,
        Some(Vec3::new(9.0, 0.0, 0.0))
    );
    assert!(
        overlay_get(b).is_none(),
        "writing entity A must not create a pending entry for B"
    );
    end_script_overlay();
}
