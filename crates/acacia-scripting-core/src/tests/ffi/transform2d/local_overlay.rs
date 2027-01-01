/// Read-your-writes: in deferred mode, set_position_2d then get_position_2d
/// returns the freshly written value within the same overlay scope.
#[test]
fn deferred_read_your_writes_position_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0);
        let pos = get_position(entity);

        assert_eq!(pos, FfiVec2 { x: 5.0, y: 6.0 });

        // The live world is still untouched (write was only deferred + overlaid).
        scope.with_mut(|world| {
            let live = world
                .get_component::<Transform2D>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(live.local_position(), Vector2::ZERO, "live world must not be mutated");
        });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Read-your-writes for the dedicated 2D rotation setter.
#[test]
fn deferred_read_your_writes_rotation_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        set_rotation(entity, 2.5);
        assert_eq!(get_rotation(entity), 2.5, "rotation reads through overlay");

        // Live world unchanged (still the start-of-phase 1.0).
        scope.with_mut(|world| {
            let live = world
                .get_component::<Transform2D>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(live.local_rotation(), 1.0, "live rotation must not be mutated");
        });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Move-then-clamp: a read of the just-written value drives a conditional
/// second write, and the final read composes both writes within one scope.
#[test]
fn deferred_move_then_clamp_composes_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y);
        }
        let clamped = get_position(entity);

        assert_eq!(clamped, FfiVec2 { x: 10.0, y: 1.0 });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Field merge: writing only position must leave rotation/scale reads
/// returning the LIVE values, not defaults.
#[test]
fn deferred_position_write_merges_over_live_transform_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec2 { x: 9.0, y: 9.0 },
            "pending position must read through"
        );
        assert_eq!(t.rotation, 1.0, "rotation must come from live component");
        assert_eq!(
            t.scale,
            FfiVec2 { x: 2.0, y: 3.0 },
            "scale must come from live component"
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Cross-script snapshot: script A's pending write must NOT leak into
/// script B's overlay scope; B sees the start-of-phase snapshot.
#[test]
fn deferred_cross_script_sees_snapshot_not_other_scripts_write_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec2 { x: 0.0, y: 0.0 },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Cross-phase visibility: a deferred 2D write is NOT live during the
/// dispatch scope, but after `flush_core_commands` the live world reflects
/// it. The overlay is also cleared once the script scope ends.
#[test]
fn deferred_write_becomes_live_after_flush_2d() {
    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    enter_world(&mut world, |scope| {
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        scope.with_mut(|world| {
            let before = world.get_component::<Transform2D>(e).unwrap();
            assert_eq!(
                before.local_position(),
                Vector2::ZERO,
                "live world must not be mutated before flush"
            );
            drop(before);
        });

        // The world pointer must be released before flush takes &mut world.
    })
    .expect("no world is bound");
    exit_deferred();

    // Phase-boundary flush applies the buffered write to the live world.
    crate::script_commands::flush_core_commands(&mut world);

    let after = world.get_component::<Transform2D>(e).unwrap();
    assert_eq!(
        after.local_position(),
        Vector2::new(5.0, 6.0),
        "next phase must observe the flushed write"
    );
    // Other fields are preserved by the SetPosition2D flush.
    assert_eq!(
        after.local_scale(),
        Vector2::new(2.0, 3.0),
        "scale must be unchanged by a position-only write"
    );
    assert_eq!(
        after.local_rotation(),
        1.0,
        "rotation must be unchanged by a position-only write"
    );
}

/// A deferred whole-transform write replaces every field after flush.
#[test]
fn deferred_set_transform_replaces_after_flush_2d() {
    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    enter_world(&mut world, |_| {
        enter_deferred();

        let new_t = FfiTransform2D {
            position: FfiVec2 { x: 7.0, y: 8.0 },
            rotation: 0.5,
            scale: FfiVec2 { x: 4.0, y: 5.0 },
        };

        begin_script_overlay();
        set_transform(entity, new_t);
        // Read-your-writes: all fields reflect the pending whole-transform write.
        let t = get_transform(entity);
        assert_eq!(t, new_t, "whole-transform write must read through");
        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    crate::script_commands::flush_core_commands(&mut world);

    let after = world.get_component::<Transform2D>(e).unwrap();
    assert_eq!(after.local_position(), Vector2::new(7.0, 8.0));
    assert_eq!(after.local_rotation(), 0.5);
    assert_eq!(after.local_scale(), Vector2::new(4.0, 5.0));
}

/// Non-deferred (editor) path is unchanged: set writes the live world
/// immediately and get reflects it without any overlay or buffered command.
#[test]
fn non_deferred_writes_are_immediate_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0);
        assert_eq!(get_position(entity), FfiVec2 { x: 3.0, y: 4.0 });

        set_rotation(entity, 0.75);
        assert_eq!(get_rotation(entity), 0.75);

        // Live world reflects the writes immediately.
        scope.with_mut(|world| {
            let live = world
                .get_component::<Transform2D>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(live.local_position(), Vector2::new(3.0, 4.0));
            assert_eq!(live.local_rotation(), 0.75);
        });
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");
    })
    .expect("no world is bound");
}
