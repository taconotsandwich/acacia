    /// Read-your-writes: in deferred mode, set_position then get_position
    /// returns the freshly written value within the same overlay scope.
    #[test]
    fn deferred_read_your_writes_position() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0, 7.0);
        let pos = get_position(entity);

        assert_eq!(
            pos,
            FfiVec3 {
                x: 5.0,
                y: 6.0,
                z: 7.0
            }
        );

        // The live world is still untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::ZERO, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Move-then-clamp: a read of the just-written value drives a conditional
    /// second write, and the final read composes both writes within one scope.
    #[test]
    fn deferred_move_then_clamp_composes() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0, 2.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y, moved.z);
        }
        let clamped = get_position(entity);

        assert_eq!(
            clamped,
            FfiVec3 {
                x: 10.0,
                y: 1.0,
                z: 2.0
            }
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Field merge: writing only position must leave rotation/scale reads
    /// returning the LIVE values, not defaults.
    #[test]
    fn deferred_position_write_merges_over_live_transform() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec3 {
                x: 9.0,
                y: 9.0,
                z: 9.0
            },
            "pending position must read through"
        );
        assert_eq!(
            Quat::from(t.rotation),
            Quat::from_rotation_z(1.0),
            "rotation must come from live component"
        );
        assert_eq!(
            Vec3::from(t.scale),
            Vec3::new(2.0, 3.0, 4.0),
            "scale must come from live component"
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_sees_snapshot_not_other_scripts_write() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred position write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live world reflects
    /// it (simulating the next phase observing the write). The overlay is also
    /// cleared once the script scope ends, so no pending write survives.
    #[test]
    fn deferred_write_becomes_live_after_flush() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0, 7.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            before.position,
            Vec3::ZERO,
            "live world must not be mutated before flush"
        );
        drop(before);

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();

        // Phase-boundary flush applies the buffered write to the live world.
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            after.position,
            Vec3::new(5.0, 6.0, 7.0),
            "next phase must observe the flushed write"
        );
        // Other fields are preserved by the SetPosition flush.
        assert_eq!(
            after.scale,
            Vec3::new(2.0, 3.0, 4.0),
            "scale must be unchanged by a position-only write"
        );
    }

    /// Order-independence / determinism: two scripts run in one phase. Script A
    /// writes its own entity's position and reads B's; script B writes its own
    /// and reads A's. Each must see the OTHER at the start-of-phase snapshot
    /// (never the other's pending write), and after the phase flush BOTH writes
    /// are live. Running the scopes in the opposite order yields the identical
    /// final state, proving the result is independent of dispatch order.
    #[test]
    fn deferred_two_scripts_order_independent() {
        // Build a world with two entities, each starting at a distinct position.
        fn setup_two() -> (World, FfiEntity, FfiEntity) {
            clear_world_ptr();
            exit_deferred();
            let _ = take_commands();
            end_script_overlay();

            let mut world = World::new();
            world.register_component::<LocalTransform3D>("LocalTransform3D");
            let a = world.spawn();
            world.add_component(
                a,
                LocalTransform3D {
                    position: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            let b = world.spawn();
            world.add_component(
                b,
                LocalTransform3D {
                    position: Vec3::new(2.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            (world, FfiEntity::from(a), FfiEntity::from(b))
        }

        // Script A: write own (a) position, then observe the other (b).
        // Returns what A read for b's x.
        fn run_script_a(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(a, 10.0, 0.0, 0.0);
            let seen_b = get_position(b).x;
            end_script_overlay();
            seen_b
        }

        // Script B: write own (b) position, then observe the other (a).
        // Returns what B read for a's x.
        fn run_script_b(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(b, 20.0, 0.0, 0.0);
            let seen_a = get_position(a).x;
            end_script_overlay();
            seen_a
        }

        fn live_x(world: &World, entity: FfiEntity) -> f32 {
            world
                .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
                .unwrap()
                .position
                .x
        }

        // --- Ordering 1: A then B ---
        let (mut world, a, b) = setup_two();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        let a_saw_b = run_script_a(a, b);
        let b_saw_a = run_script_b(a, b);

        assert_eq!(
            a_saw_b, 2.0,
            "A must read B's start-of-phase value, not B's pending write"
        );
        assert_eq!(
            b_saw_a, 1.0,
            "B must read A's start-of-phase value, not A's pending write"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        assert_eq!(
            live_x(&world, a),
            10.0,
            "A's write must be live after flush"
        );
        assert_eq!(
            live_x(&world, b),
            20.0,
            "B's write must be live after flush"
        );

        // --- Ordering 2: B then A (symmetric) ---
        let (mut world2, a2, b2) = setup_two();
        set_world_ptr(&mut world2 as *mut World);
        enter_deferred();

        let b_saw_a2 = run_script_b(a2, b2);
        let a_saw_b2 = run_script_a(a2, b2);

        assert_eq!(
            b_saw_a2, 1.0,
            "B must still read A's start-of-phase value regardless of order"
        );
        assert_eq!(
            a_saw_b2, 2.0,
            "A must still read B's start-of-phase value regardless of order"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world2);

        // Final state is identical to ordering 1: dispatch order does not matter.
        assert_eq!(
            live_x(&world2, a2),
            10.0,
            "final A state must be order-independent"
        );
        assert_eq!(
            live_x(&world2, b2),
            20.0,
            "final B state must be order-independent"
        );
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay.
    #[test]
    fn non_deferred_writes_are_immediate() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0, 5.0);
        let pos = get_position(entity);
        assert_eq!(
            pos,
            FfiVec3 {
                x: 3.0,
                y: 4.0,
                z: 5.0
            }
        );

        // Live world reflects the write immediately.
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::new(3.0, 4.0, 5.0));
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");

        clear_world_ptr();
    }
