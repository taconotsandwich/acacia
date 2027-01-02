use super::*;
use acacia_core::Vector2;
use acacia_core::engine::EntityBits;

fn sample_transform_2d(x: f32, y: f32) -> FfiTransform2D {
    FfiTransform2D {
        position: crate::types::FfiVec2 { x, y },
        rotation: 0.25,
        scale: crate::types::FfiVec2 { x: 3.0, y: 4.0 },
    }
}

#[test]
fn flush_set_transform_2d() {
    let mut world = setup();
    world.register_component::<acacia_ecs::transform2d::Transform2D>("Transform2D");
    let entity = world.spawn();

    push_command(CoreCommand::SetTransform2D {
        entity,
        transform: sample_transform_2d(1.0, 2.0),
    });
    flush_core_commands(&mut world);

    let lt = world.get_component::<acacia_ecs::transform2d::Transform2D>(entity);
    assert!(lt.is_some(), "Transform2D must exist after flush");
    let lt = lt.unwrap();
    assert_eq!(lt.local_position(), Vector2::new(1.0, 2.0));
    assert_eq!(lt.local_rotation(), 0.25);
    assert_eq!(lt.local_scale(), Vector2::new(3.0, 4.0));
}

#[test]
fn flush_set_position_2d_preserves_other_fields() {
    let mut world = setup();
    world.register_component::<acacia_ecs::transform2d::Transform2D>("Transform2D");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::transform2d::Transform2D::identity()
            .with_local_rotation(1.0)
            .with_local_scale(Vector2::new(2.0, 2.0)),
    );

    push_command(CoreCommand::SetPosition2D {
        entity,
        position: [5.0, 6.0],
    });
    flush_core_commands(&mut world);

    let lt = world
        .get_component::<acacia_ecs::transform2d::Transform2D>(entity)
        .unwrap();
    assert_eq!(lt.local_position(), Vector2::new(5.0, 6.0));
    assert_eq!(lt.local_rotation(), 1.0, "rotation must be unchanged");
    assert_eq!(lt.local_scale(), Vector2::new(2.0, 2.0), "scale must be unchanged");
}

#[test]
fn flush_set_rotation_2d_preserves_other_fields() {
    let mut world = setup();
    world.register_component::<acacia_ecs::transform2d::Transform2D>("Transform2D");
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::transform2d::Transform2D::identity()
            .with_local_position(Vector2::new(1.0, 2.0))
            .with_local_scale(Vector2::new(2.0, 2.0)),
    );

    push_command(CoreCommand::SetRotation2D { entity, rotation: 1.5 });
    flush_core_commands(&mut world);

    let lt = world
        .get_component::<acacia_ecs::transform2d::Transform2D>(entity)
        .unwrap();
    assert_eq!(lt.local_rotation(), 1.5);
    assert_eq!(
        lt.local_position(),
        Vector2::new(1.0, 2.0),
        "position must be unchanged"
    );
    assert_eq!(lt.local_scale(), Vector2::new(2.0, 2.0), "scale must be unchanged");
}

#[test]
fn overlay_records_position_2d_field_only() {
    begin_script_overlay();
    let entity = Entity::new(20, 1);
    overlay_record_position_2d(entity, Vec2::new(1.0, 2.0));

    let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec2::new(1.0, 2.0)));
    assert_eq!(pending.rotation, None, "rotation must stay unset");
    assert_eq!(pending.scale, None, "scale must stay unset");
    end_script_overlay();
}

#[test]
fn overlay_records_rotation_2d_field_only() {
    begin_script_overlay();
    let entity = Entity::new(21, 1);
    overlay_record_rotation_2d(entity, 0.5);

    let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
    assert_eq!(pending.rotation, Some(0.5));
    assert_eq!(pending.position, None, "position must stay unset");
    assert_eq!(pending.scale, None, "scale must stay unset");
    end_script_overlay();
}

#[test]
fn overlay_records_transform_2d_all_fields() {
    begin_script_overlay();
    let entity = Entity::new(22, 1);
    overlay_record_transform_2d(entity, sample_transform_2d(1.0, 2.0));

    let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec2::new(1.0, 2.0)));
    assert_eq!(pending.rotation, Some(0.25));
    assert_eq!(pending.scale, Some(Vec2::new(3.0, 4.0)));
    end_script_overlay();
}

#[test]
fn overlay_2d_persists_between_callbacks_and_clears_at_packet_end() {
    let entity = Entity::new(23, 1);

    begin_script_overlay();
    overlay_record_position_2d(entity, Vec2::new(1.0, 1.0));
    assert!(overlay_get_2d(entity).is_some());
    end_script_overlay();

    assert!(
        overlay_get_2d(entity).is_none(),
        "end_script_overlay must clear pending 2D writes"
    );

    // A subsequent callback keeps successful phase-batched transforms visible.
    begin_script_overlay();
    overlay_record_position_2d(entity, Vec2::new(2.0, 2.0));
    begin_script_overlay();
    assert_eq!(
        overlay_get_2d(entity).and_then(|pending| pending.position),
        Some(Vec2::new(2.0, 2.0)),
        "begin_script_overlay must preserve phase-batched 2D writes"
    );
    end_script_overlay();
    assert!(overlay_get_2d(entity).is_none());
}

#[test]
fn overlay_2d_isolates_entities() {
    begin_script_overlay();
    let a = Entity::new(24, 1);
    let b = Entity::new(25, 1);
    overlay_record_position_2d(a, Vec2::new(9.0, 0.0));

    assert_eq!(overlay_get_2d(a).unwrap().position, Some(Vec2::new(9.0, 0.0)));
    assert!(
        overlay_get_2d(b).is_none(),
        "writing entity A must not create a pending entry for B"
    );
    end_script_overlay();
}
