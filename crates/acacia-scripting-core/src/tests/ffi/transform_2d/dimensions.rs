    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDim2D"
        }
    }

    fn fresh_marked_world(dim: u8) -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.insert_resource(crate::node_guard::tests::test_hooks(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        }));
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<TestDim>("TestDim2D");
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        (world, FfiEntity::from(e))
    }

    fn identity_2d() -> FfiTransform2D {
        FfiTransform2D {
            position: FfiVec2 { x: 1.0, y: 2.0 },
            rotation: 0.0,
            scale: FfiVec2 { x: 1.0, y: 1.0 },
        }
    }

    /// Immediate set_transform_2d on a general node is rejected and inserts nothing.
    #[test]
    fn immediate_set_transform_2d_on_general_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// Immediate set_transform_2d on a 3D node is rejected (dimension disagrees).
    #[test]
    fn immediate_set_transform_2d_on_3d_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_3D);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// A 2D-marked node still accepts a 2D transform insert.
    #[test]
    fn immediate_set_transform_2d_on_2d_node_is_allowed() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_2D);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_some());
    }

    /// Deferred set_transform_2d on a general node is rejected and enqueues nothing.
    #[test]
    fn deferred_set_transform_2d_on_general_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "rejected write must not enqueue"
        );
        clear_world_ptr();
    }
