    #[test]
    fn world_starts_empty() {
        let w = RapierBackend2D::new();
        assert_eq!(w.body_count(), 0);
        assert_eq!(w.collider_count(), 0);
    }

    #[test]
    fn registry_lazy_creation() {
        let mut reg = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
                Box::new(RapierBackend2D::new())
            }),
            Vec2::new(0.0, -9.81),
        );
        assert!(!reg.contains(WorldId2D(0)));
        let _ = reg.get_or_default(WorldId2D(0));
        assert!(reg.contains(WorldId2D(0)));
        assert!(!reg.contains(WorldId2D(7)));
    }

    #[test]
    fn registry_default_gravity_propagates() {
        let mut reg = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
                Box::new(RapierBackend2D::new())
            }),
            Vec2::new(0.0, -20.0),
        );
        let w = reg.get_or_default(WorldId2D(3));
        assert_eq!(w.gravity, Vec2::new(0.0, -20.0));
    }

    #[test]
    fn sync_inserts_body() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(e, &rb, Vec2::new(0.0, 5.0), 0.0, None, None, None, None);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(e).is_some());
    }

    #[test]
    fn sync_inserts_collider() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::circle(0.5);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None, None, None);
        assert_eq!(w.body_count(), 1);
        assert_eq!(w.collider_count(), 1);
    }

    #[test]
    fn rebuild_collider_changes_shape() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::rect(Vec2::ONE);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None, None, None);

        w.rebuild_collider(e, &Collider2D::circle(2.0), None, None, None);
        let ch = w.lookup_collider(e).unwrap();
        let col = w.collider_set.get(ch).unwrap();
        let ball = col.shape().as_ball().unwrap();
        assert!((ball.radius - 2.0).abs() < 1e-5);
    }

    #[test]
    fn cleanup_removes_dead_body() {
        let mut w = RapierBackend2D::new();
        let alive = Entity::new(1, 1);
        let dead = Entity::new(2, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(alive, &rb, Vec2::ZERO, 0.0, None, None, None, None);
        w.sync_entity(dead, &rb, Vec2::ZERO, 0.0, None, None, None, None);
        assert_eq!(w.body_count(), 2);

        let mut alive_set: HashSet<Entity> = HashSet::new();
        alive_set.insert(alive);
        w.cleanup_dead(&alive_set);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(alive).is_some());
        assert!(w.lookup_body(dead).is_none());
    }

    #[test]
    fn cleanup_dead_reuses_tracked_entity_scratch() {
        let mut w = RapierBackend2D::new();
        let rb = Rigidbody2D::default();
        let mut alive_set: HashSet<Entity> = HashSet::new();
        for index in 0..32 {
            let entity = Entity::new(index, 1);
            w.sync_entity(entity, &rb, Vec2::ZERO, 0.0, None, None, None, None);
            alive_set.insert(entity);
        }

        // First cleanup grows the reused scratch buffer to fit the tracked working
        // set and drains it in place.
        w.cleanup_dead(&alive_set);
        let capacity = w.cleanup_tracked_entities.capacity();
        assert!(
            capacity >= 32,
            "scratch must fit the 32-entity tracked working set"
        );
        assert!(w.cleanup_tracked_entities.is_empty());

        // Every later cleanup over the same set reuses that buffer verbatim: the
        // scratch is a retained `Vec` drained with `pop`, never reallocated, so its
        // capacity is stable across calls.
        for _ in 0..3 {
            w.cleanup_dead(&alive_set);
            assert_eq!(w.cleanup_tracked_entities.capacity(), capacity);
            assert!(w.cleanup_tracked_entities.is_empty());
        }
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut w = RapierBackend2D::new();
        let static_rb = Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Rigidbody2D::default()
        };
        let dynamic_rb = Rigidbody2D {
            gravity_scale: 0.0,
            ..Rigidbody2D::default()
        };
        let box_collider = Collider2D::rect(Vec2::ONE);
        let ball_collider = Collider2D::circle(0.5);

        let static_body = Entity::new(1, 1);
        let dynamic_body = Entity::new(2, 1);
        w.sync_entity(
            static_body,
            &static_rb,
            Vec2::ZERO,
            0.0,
            Some(&box_collider),
            None,
            None,
            None,
        );
        w.sync_entity(
            dynamic_body,
            &dynamic_rb,
            Vec2::ZERO,
            0.0,
            Some(&ball_collider),
            None,
            None,
            None,
        );

        let sensor = Entity::new(3, 1);
        let sensor_ball = Entity::new(4, 1);
        let sensor_props = ColliderProps2D {
            is_trigger: true,
            ..ColliderProps2D::default()
        };
        w.sync_entity(
            sensor,
            &static_rb,
            Vec2::new(10.0, 0.0),
            0.0,
            Some(&box_collider),
            Some(&sensor_props),
            None,
            None,
        );
        w.sync_entity(
            sensor_ball,
            &dynamic_rb,
            Vec2::new(10.0, 0.0),
            0.0,
            Some(&ball_collider),
            None,
            None,
            None,
        );

        w.step_simulation(1.0 / 60.0, Vec2::ZERO);
        assert!(w
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind2D::Enter)));
        assert!(w
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind2D::Enter)));
        let collision_scratch_capacity = w.event_collision_pairs_scratch.capacity();
        let trigger_scratch_capacity = w.event_trigger_pairs_scratch.capacity();
        assert!(collision_scratch_capacity >= w.active_collisions.len());
        assert!(trigger_scratch_capacity >= w.active_triggers.len());
        assert!(w.event_collision_pairs_scratch.is_empty());
        assert!(w.event_trigger_pairs_scratch.is_empty());
        w.pending_collision_events.clear();
        w.pending_trigger_events.clear();

        w.step_simulation(1.0 / 60.0, Vec2::ZERO);
        assert_eq!(
            w.event_collision_pairs_scratch.capacity(),
            collision_scratch_capacity
        );
        assert_eq!(
            w.event_trigger_pairs_scratch.capacity(),
            trigger_scratch_capacity
        );
        assert!(w.event_collision_pairs_scratch.is_empty());
        assert!(w.event_trigger_pairs_scratch.is_empty());
        assert!(w
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind2D::Stay)));
        assert!(w
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind2D::Stay)));
    }

    #[test]
    fn event_drain_iterators_reuse_pending_event_capacity() {
        let mut w = PhysicsWorld2D::from_backend(Box::new(RapierBackend2D::new()), Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        let capacities = {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
            backend.pending_collision_events.push(CollisionEvent2D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind2D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind2D::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_break_events.reserve(4);
        let jb_capacity = w.pending_joint_break_events.capacity();
        w.pending_joint_break_events.push(JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            assert_eq!(backend.drain_collision_events_iter().count(), 1);
            assert_eq!(backend.drain_trigger_events_iter().count(), 1);
        }
        assert_eq!(w.pending_joint_break_events.drain(..).count(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_joint_break_events.capacity(), jb_capacity);
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut w = PhysicsWorld2D::from_backend(Box::new(RapierBackend2D::new()), Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        let capacities = {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
            backend.pending_collision_events.push(CollisionEvent2D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind2D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind2D::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_break_events.reserve(4);
        let jb_capacity = w.pending_joint_break_events.capacity();
        w.pending_joint_break_events.push(JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        assert_eq!(w.drain_collision_events().len(), 1);
        assert_eq!(w.drain_trigger_events().len(), 1);
        assert_eq!(w.drain_joint_break_events().len(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_joint_break_events.capacity(), jb_capacity);
    }

    #[test]
    fn combine_mode_into_rapier() {
        assert_eq!(
            combine_rule_2d(CombineMode2D::Average),
            CoefficientCombineRule::Average
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Minimum),
            CoefficientCombineRule::Min
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Maximum),
            CoefficientCombineRule::Max
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Multiply),
            CoefficientCombineRule::Multiply
        );
    }
