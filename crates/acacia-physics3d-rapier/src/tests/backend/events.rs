    #[test]
    fn collision_event_generated_for_overlapping_bodies() {
        let (mut world, ea, eb) = make_overlapping_world();
        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "expected at least one collision event for overlapping bodies"
        );
        let has_pair = events.iter().any(|e| {
            (e.entity_a == ea && e.entity_b == eb) || (e.entity_a == eb && e.entity_b == ea)
        });
        assert!(
            has_pair,
            "collision event should involve the two overlapping entities"
        );
    }

    #[test]
    fn drain_collision_events_clears_buffer() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        let first = world.drain_collision_events();
        assert!(!first.is_empty());
        let second = world.drain_collision_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn drain_trigger_events_clears_buffer() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty(), "should have trigger enter events");
        let second = world.drain_trigger_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn collision_enter_only_fires_once() {
        let (mut world, _, _) = make_overlapping_world();

        step_world(&mut world, 2);
        let first_events = world.drain_collision_events();
        let enter_count = first_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Enter)
            .count();
        assert!(enter_count >= 1, "expected at least one Enter event");

        step_world(&mut world, 2);
        let second_events = world.drain_collision_events();
        let second_enter_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Enter)
            .count();
        assert_eq!(
            second_enter_count, 0,
            "Enter event should only fire once while contact is sustained"
        );
        let stay_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Stay)
            .count();
        assert!(
            stay_count >= 1,
            "Stay events should fire while contact is sustained"
        );
    }

    fn make_trigger_world() -> (RapierBackend3D, Entity, Entity) {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(10, 1);
        let eb = Entity::new(11, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        (world, ea, eb)
    }

    #[test]
    fn trigger_enter_event_for_overlapping_triggers() {
        let (mut world, _, _) = make_trigger_world();
        step_world(&mut world, 2);
        let events = world.drain_trigger_events();
        assert!(!events.is_empty(), "expected trigger enter event");
        let enter = events.iter().find(|e| e.kind == TriggerEventKind3D::Enter);
        assert!(enter.is_some(), "should have an Enter trigger event");
    }

    #[test]
    fn trigger_enter_only_fires_once() {
        let (mut world, _, _) = make_trigger_world();

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty());

        step_world(&mut world, 2);
        let second = world.drain_trigger_events();
        let second_enters: Vec<_> = second
            .iter()
            .filter(|e| e.kind == TriggerEventKind3D::Enter)
            .collect();
        assert!(
            second_enters.is_empty(),
            "Enter should not repeat while overlapping"
        );
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut world = RapierBackend3D::new();

        let collision_a = Entity::new(20, 1);
        let collision_b = Entity::new(21, 1);
        let body_a = world.insert_body(
            collision_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let body_b = world.insert_body(
            collision_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(collision_a, ColliderBuilder::ball(1.0).build(), body_a);
        world.insert_collider(collision_b, ColliderBuilder::ball(1.0).build(), body_b);

        let trigger_a = Entity::new(22, 1);
        let trigger_b = Entity::new(23, 1);
        let trigger_body_a = world.insert_body(
            trigger_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(10.0, 0.0, 0.0))
                .build(),
        );
        let trigger_body_b = world.insert_body(
            trigger_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(10.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(
            trigger_a,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_a,
        );
        world.insert_collider(
            trigger_b,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_b,
        );

        step_world(&mut world, 2);
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind3D::Enter)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind3D::Enter)));
        let collision_scratch_capacity = world.event_collision_pairs_scratch.capacity();
        let trigger_scratch_capacity = world.event_trigger_pairs_scratch.capacity();
        assert!(collision_scratch_capacity >= world.active_collisions.len());
        assert!(trigger_scratch_capacity >= world.active_triggers.len());
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        world.pending_collision_events.clear();
        world.pending_trigger_events.clear();

        step_world(&mut world, 1);
        assert_eq!(
            world.event_collision_pairs_scratch.capacity(),
            collision_scratch_capacity
        );
        assert_eq!(
            world.event_trigger_pairs_scratch.capacity(),
            trigger_scratch_capacity
        );
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind3D::Stay)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind3D::Stay)));
    }

    #[test]
    fn layer_filtering_blocks_non_colliding_layers() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_1, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 5);
        let events = world.drain_collision_events();
        assert!(
            events.is_empty(),
            "non-colliding layers should produce no collision events, got {}",
            events.len()
        );
    }

    #[test]
    fn layer_filtering_allows_colliding_layers() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_2, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_1, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "enabled layer pairs should produce collision events"
        );
    }

    #[test]
    fn pending_events_accessible_without_drain() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        assert!(
            !world.pending_collision_events.is_empty(),
            "pending_collision_events should be accessible directly"
        );
    }

    #[test]
    fn facade_preserves_neutral_world_observers() {
        let mut world =
            acacia_physics3d::PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()));

        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
        assert_eq!(world.joint_count(), 0);
        assert!(world.tracked_entities().is_empty());
        assert!(world.collision_events().is_empty());
        assert!(world.trigger_events().is_empty());

        world.remove_collider(Entity::new(1, 1));
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut world =
            acacia_physics3d::PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()));
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        {
            let backend = world
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend3D>()
                .unwrap();
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
        }
        world.pending_joint_broken_events.reserve(4);
        let capacities = {
            let backend = world
                .backend_as_any()
                .downcast_ref::<RapierBackend3D>()
                .unwrap();
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
                world.pending_joint_broken_events.capacity(),
            )
        };

        {
            let backend = world
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend3D>()
                .unwrap();
            backend.pending_collision_events.push(CollisionEvent3D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind3D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: Vec3::ZERO,
            });
            backend.pending_trigger_events.push(TriggerEvent3D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind3D::Enter,
            });
        }
        world
            .pending_joint_broken_events
            .push(acacia_physics3d::JointBrokenEvent3D {
                joint_entity: Entity::new(3, 1),
                body_a: a,
                body_b: b,
                breaking_force: 1.0,
                breaking_torque: 0.0,
            });

        assert_eq!(world.drain_collision_events().len(), 1);
        assert_eq!(world.drain_trigger_events().len(), 1);
        assert_eq!(world.drain_joint_broken_events().len(), 1);

        {
            let backend = world
                .backend_as_any()
                .downcast_ref::<RapierBackend3D>()
                .unwrap();
            assert!(backend.pending_collision_events.is_empty());
            assert!(backend.pending_trigger_events.is_empty());
            assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
            assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        }
        assert!(world.pending_joint_broken_events.is_empty());
        assert_eq!(world.pending_joint_broken_events.capacity(), capacities.2);
    }
