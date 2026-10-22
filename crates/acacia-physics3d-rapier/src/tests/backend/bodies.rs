    fn make_kinematic_body() -> RigidBody {
        RigidBodyBuilder::kinematic_position_based().build()
    }

    #[test]
    fn ccd_disabled_by_default() {
        let body = RigidBodyBuilder::dynamic().build();
        assert!(!body.is_ccd_enabled(), "CCD should be off by default");
    }

    #[test]
    fn ccd_enabled_when_set() {
        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        assert!(
            body.is_ccd_enabled(),
            "CCD should be on when explicitly enabled"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_enable() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(10, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(false).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(true);

        assert!(
            world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be enabled after sync"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_disable() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(11, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(false);

        assert!(
            !world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be disabled after sync"
        );
    }

    #[test]
    fn move_position_moves_kinematic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(20, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = Vec3::new(5.0, 10.0, 3.0);
        world.move_position(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_pos = body.next_position().translation;
        assert!(
            (next_pos.x - 5.0).abs() < 1e-5,
            "next x should be 5.0, got {}",
            next_pos.x
        );
        assert!(
            (next_pos.y - 10.0).abs() < 1e-5,
            "next y should be 10.0, got {}",
            next_pos.y
        );
        assert!(
            (next_pos.z - 3.0).abs() < 1e-5,
            "next z should be 3.0, got {}",
            next_pos.z
        );
    }

    #[test]
    fn move_position_is_noop_for_dynamic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(21, 1);
        world.insert_body(entity, make_dynamic_body());

        world.move_position(entity, Vec3::new(99.0, 99.0, 99.0));

        let body = world.get_body(entity).unwrap();
        let pos = body.position().translation;
        assert!(
            (pos.x).abs() < 1e-5 && (pos.y).abs() < 1e-5 && (pos.z).abs() < 1e-5,
            "dynamic body position should be unchanged"
        );
    }

    #[test]
    fn move_rotation_rotates_kinematic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(22, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_rotation(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_rot = body.next_position().rotation;
        assert!(
            (next_rot.x - target.x).abs() < 1e-5
                && (next_rot.y - target.y).abs() < 1e-5
                && (next_rot.z - target.z).abs() < 1e-5
                && (next_rot.w - target.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn move_position_and_rotation_preserve_same_step_target() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(23, 1);
        world.insert_body(entity, make_kinematic_body());

        let target_position = Vec3::new(5.0, 10.0, 3.0);
        let target_rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_position(entity, target_position);
        world.move_rotation(entity, target_rotation);

        let body = world.get_body(entity).unwrap();
        let next = body.next_position();
        assert_eq!(vec3_from_rapier(next.translation), target_position);
        assert!(
            (next.rotation.x - target_rotation.x).abs() < 1e-5
                && (next.rotation.y - target_rotation.y).abs() < 1e-5
                && (next.rotation.z - target_rotation.z).abs() < 1e-5
                && (next.rotation.w - target_rotation.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn attach_child_collider_to_parent_body() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(30, 1);
        let child_entity = Entity::new(31, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        let _ = body_handle;

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(result.is_some(), "attach should succeed when parent exists");
        assert_eq!(world.collider_count(), 1);
        assert!(world.lookup_collider(child_entity).is_some());
    }

    #[test]
    fn attach_child_collider_returns_none_for_missing_parent() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(99, 1);
        let child_entity = Entity::new(100, 1);

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(
            result.is_none(),
            "attach should fail when parent does not exist"
        );
    }

    #[test]
    fn compound_parent_and_child_both_have_colliders() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(40, 1);
        let child_entity = Entity::new(41, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        let child_collider = ColliderBuilder::cuboid(0.5, 0.5, 0.5).build();
        world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert_eq!(
            world.collider_count(),
            2,
            "parent and child should each have a collider"
        );
    }

    #[test]
    fn compound_removing_parent_removes_all_colliders() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(50, 1);
        let child_entity = Entity::new(51, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );
        assert_eq!(world.collider_count(), 2);

        world.remove_body(parent_entity);

        assert_eq!(world.body_count(), 0, "body should be removed");
        assert_eq!(
            world.collider_count(),
            0,
            "all colliders should be removed with body"
        );
        assert!(world.lookup_collider(parent_entity).is_none());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn compound_removing_child_does_not_remove_parent() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(60, 1);
        let child_entity = Entity::new(61, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );

        world.remove_collider(child_entity);

        assert_eq!(world.body_count(), 1, "parent body should still exist");
        assert_eq!(
            world.collider_count(),
            1,
            "only parent collider should remain"
        );
        assert!(world.lookup_body(parent_entity).is_some());
        assert!(world.lookup_collider(parent_entity).is_some());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn raycast_layer_mask_blocks_hit() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(20, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(
            hit.is_none(),
            "layer mask should block hit against GROUP_2 collider"
        );
    }

    #[test]
    fn raycast_layer_mask_allows_matching_hit() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(21, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups = InteractionGroups::new(Group::GROUP_1, Group::ALL, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(hit.is_some(), "GROUP_1 mask should match GROUP_1 collider");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn despawn_cleans_stale_collision_pairs() {
        let (mut world, ea, _eb) = make_overlapping_world();

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            events.iter().any(|e| e.kind == CollisionEventKind3D::Enter),
            "should have an Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_collision_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit Exit events for active pairs"
        );
        assert!(
            world.active_collisions.is_empty(),
            "active_collisions should be empty after body removal"
        );
        assert_eq!(world.body_count(), 1, "only one body should remain");
    }

    #[test]
    fn despawn_cleans_stale_trigger_pairs() {
        let (mut world, ea, _eb) = make_trigger_world();

        step_world(&mut world, 3);
        let events = world.drain_trigger_events();
        assert!(
            events.iter().any(|e| e.kind == TriggerEventKind3D::Enter),
            "should have a trigger Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_trigger_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == TriggerEventKind3D::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit trigger Exit events for active pairs"
        );
        assert!(
            world.active_triggers.is_empty(),
            "active_triggers should be empty after body removal"
        );
    }

    #[test]
    fn tracked_entities_returns_all_bodies() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());

        let tracked = world.tracked_entities();
        assert_eq!(tracked.len(), 2);
        assert!(tracked.contains(&e1));
        assert!(tracked.contains(&e2));
    }

    #[test]
    fn cleanup_dead_reuses_live_and_tracked_scratch_sets() {
        let mut world = RapierBackend3D::new();
        let mut alive = Vec::new();
        for index in 0..32 {
            let entity = Entity::new(index, 1);
            world.insert_body(entity, make_dynamic_body());
            alive.push(entity);
        }

        // Warm the scratch sets to their steady-state allocation before pinning a
        // baseline. `cleanup_tracked_entities` is drained entry-by-entry with
        // `remove`, which leaves hash-table tombstones; the first drain settles a
        // table that was never tombstoned, so it reports a different `capacity()`
        // than every later drain. That hash-seed-dependent settling lives entirely
        // in this one warm-up cycle, after which the buffers are reused verbatim and
        // their capacity is stable. (Asserting exact capacity straight after the
        // first drain was the flake: the seed decided whether cycle one matched
        // cycle two.)
        world.cleanup_dead_with_alive(alive.iter().copied());

        world.cleanup_dead_with_alive(alive.iter().copied());
        let live_capacity = world.cleanup_live_entities.capacity();
        let tracked_capacity = world.cleanup_tracked_entities.capacity();
        assert!(
            live_capacity >= 32,
            "live scratch must retain room for the 32-entity working set"
        );
        assert!(
            tracked_capacity > 0,
            "tracked scratch must keep its allocation for reuse, not be freshly allocated per call"
        );
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        // Re-running over the same working set reuses both steady-state buffers
        // without reallocating: capacity is unchanged.
        world.cleanup_dead_with_alive(alive.iter().copied());
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        // Shrinking the alive set still removes the now-dead bodies while reusing
        // the same buffers (the scratch is filled from the full body set, so its
        // steady-state capacity is unchanged).
        world.cleanup_dead_with_alive(alive.iter().copied().take(16));
        assert_eq!(world.body_count(), 16);
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());
    }

    #[test]
    fn cleanup_dead_removes_the_collider_of_a_dead_child_entity() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let kept_child = Entity::new(2, 1);
        let dead_child = Entity::new(3, 1);
        let body_handle = world.insert_body(body_entity, make_static_body());
        world.insert_collider(kept_child, make_ball_collider(1.0), body_handle);
        let dead_handle = world.insert_collider(dead_child, make_ball_collider(1.0), body_handle);

        world.cleanup_dead_with_alive([body_entity, kept_child]);

        assert!(world.lookup_body(body_entity).is_some(), "the body stays");
        assert!(world.lookup_collider(kept_child).is_some());
        assert!(world.lookup_collider(dead_child).is_none());
        assert!(world.lookup_entity_by_collider(dead_handle).is_none());
        assert!(
            world.collider_set.get(dead_handle).is_none(),
            "the rapier collider of a despawned child must leave the world"
        );
        assert_eq!(world.collider_count(), 1);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());
    }
