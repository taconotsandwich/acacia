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
        w.sync_entity(e, &rb, Vec2::new(0.0, 5.0), 0.0, None, None);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(e).is_some());
    }

    #[test]
    fn sync_inserts_collider() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::circle(0.5);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None);
        assert_eq!(w.body_count(), 1);
        assert_eq!(w.collider_count(), 1);
    }

    #[test]
    fn rebuild_collider_changes_shape() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::rect(Vec2::ONE);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None);

        w.rebuild_collider(e, &Collider2D::circle(2.0), None);
        let ch = w.lookup_collider(e).unwrap();
        let col = w.core.collider_set.get(ch).unwrap();
        let ball = col.shape().as_ball().unwrap();
        assert!((ball.radius - 2.0).abs() < 1e-5);
    }

    #[test]
    fn cleanup_removes_dead_body() {
        let mut w = RapierBackend2D::new();
        let alive = Entity::new(1, 1);
        let dead = Entity::new(2, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(alive, &rb, Vec2::ZERO, 0.0, None, None);
        w.sync_entity(dead, &rb, Vec2::ZERO, 0.0, None, None);
        assert_eq!(w.body_count(), 2);

        let mut live = PhysicsLiveEntities::default();
        live.bodies.insert(alive);
        w.cleanup_dead(&live);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(alive).is_some());
        assert!(w.lookup_body(dead).is_none());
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
                phase: PhysicsEventPhase::Enter,
                contacts: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                phase: PhysicsEventPhase::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_broken_events.reserve(4);
        let jb_capacity = w.pending_joint_broken_events.capacity();
        w.pending_joint_broken_events.push(JointBrokenEvent2D {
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
        assert_eq!(w.pending_joint_broken_events.drain(..).count(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_broken_events.is_empty());
        assert_eq!(w.pending_joint_broken_events.capacity(), jb_capacity);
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
                phase: PhysicsEventPhase::Enter,
                contacts: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                phase: PhysicsEventPhase::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_broken_events.reserve(4);
        let jb_capacity = w.pending_joint_broken_events.capacity();
        w.pending_joint_broken_events.push(JointBrokenEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        assert_eq!(w.drain_collision_events().len(), 1);
        assert_eq!(w.drain_trigger_events().len(), 1);
        assert_eq!(w.drain_joint_broken_events().len(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_broken_events.is_empty());
        assert_eq!(w.pending_joint_broken_events.capacity(), jb_capacity);
    }

    #[test]
    fn combine_mode_into_rapier() {
        use acacia_core::CombineMode;
        use acacia_physics_rapier::dim2::combine_rule;
        use rapier2d::dynamics::CoefficientCombineRule;
        assert_eq!(
            combine_rule(CombineMode::Average),
            CoefficientCombineRule::Average
        );
        assert_eq!(
            combine_rule(CombineMode::Minimum),
            CoefficientCombineRule::Min
        );
        assert_eq!(
            combine_rule(CombineMode::Maximum),
            CoefficientCombineRule::Max
        );
        assert_eq!(
            combine_rule(CombineMode::Multiply),
            CoefficientCombineRule::Multiply
        );
    }
