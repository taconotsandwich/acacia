mod dual_path_tests {
    //! Coverage for the deferred-vs-immediate dual paths and the error guards
    //! (null pointer, no world pointer, dead entity, missing component) that the
    //! happy-path read-your-writes tests above do not reach.

    use super::*;
    use crate::ffi::world_ptr::enter_world;
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Reset thread-local dispatch state and return an empty world with the
    /// transform component registered.
    fn fresh_world() -> World {
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world
    }

    fn with_transform(world: &mut World) -> FfiEntity {
        let e = world.spawn();
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        FfiEntity::from(e)
    }

    fn identity_ffi_transform() -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: FfiQuat::from(Quat::IDENTITY),
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn set_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        enter_world(&mut world, |_| {

            let status = unsafe { acacia_entity_set_position_3d(entity, std::ptr::null()) };
            assert_eq!(status, StatusCode::InvalidArgument);

        })
        .expect("no world is bound");
    }

    #[test]
    fn get_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        enter_world(&mut world, |_| {

            let status = unsafe { acacia_entity_get_position_3d(entity, std::ptr::null_mut()) };
            assert_eq!(status, StatusCode::InvalidArgument);

        })
        .expect("no world is bound");
    }

    #[test]
    fn get_position_without_world_ptr_returns_internal_error() {
        // fresh_world() clears the thread-local pointer; we deliberately leave it unset.
        let mut world = fresh_world();
        let entity = with_transform(&mut world);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_position_on_dead_entity_returns_entity_dead() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        world.despawn(acacia_core::Entity::from(entity));
        enter_world(&mut world, |_| {

            let mut out = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
            assert_eq!(status, StatusCode::EntityDead);

        })
        .expect("no world is bound");
    }

    #[test]
    fn immediate_get_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        enter_world(&mut world, |_| {

            let mut out = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
            assert_eq!(status, StatusCode::ComponentNotFound);

        })
        .expect("no world is bound");
    }

    #[test]
    fn immediate_set_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        enter_world(&mut world, |_| {

            let pos = FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            };
            let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
            assert_eq!(status, StatusCode::ComponentNotFound);
            assert!(
                take_commands().is_empty(),
                "immediate path must not enqueue"
            );

        })
        .expect("no world is bound");
    }

    /// Contrast with the immediate path: a deferred set_position only records an
    /// overlay and queues a command, so it returns Ok even without a live
    /// component (the queued write is reconciled at flush).
    #[test]
    fn deferred_set_position_on_missing_component_is_ok() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            let pos = FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            };
            let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
            assert_eq!(status, StatusCode::Ok);
            assert!(
                !take_commands().is_empty(),
                "deferred path must enqueue a command"
            );

            end_script_overlay();
            exit_deferred();
        })
        .expect("no world is bound");
    }

    /// `set_transform_3d` inserts the component when it is missing (immediate).
    #[test]
    fn immediate_set_transform_adds_component_when_missing() {
        let mut world = fresh_world();
        let e = world.spawn();
        let entity = FfiEntity::from(e);
        enter_world(&mut world, |_| {
            let status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(status, StatusCode::Ok);

        })
        .expect("no world is bound");

        let live = world
            .get_component::<LocalTransform3D>(e)
            .expect("set_transform must add the component");
        assert_eq!(live.position, Vec3::new(1.0, 2.0, 3.0));
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook. Avoids a dependency on acacia-node (which
    // would be a cycle) while exercising the marker-based transform guard.
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDim"
        }
    }

    fn insert_test_dim_hooks(world: &mut World) {
        world.insert_resource(crate::node_guard::tests::test_hooks(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        }));
    }

    fn spawn_dim(world: &mut World, dim: u8) -> FfiEntity {
        world.register_component::<TestDim>("TestDim");
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        FfiEntity::from(e)
    }

    /// Immediate set_transform_3d on a general-marked node is rejected with
    /// DimensionMismatch and inserts nothing.
    #[test]
    fn immediate_set_transform_on_general_node_is_rejected() {
        let mut world = fresh_world();
        insert_test_dim_hooks(&mut world);
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        enter_world(&mut world, |_| {
            let status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(status, StatusCode::DimensionMismatch);

        })
        .expect("no world is bound");
        assert!(
            world
                .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
                .is_none(),
            "general node must not receive a transform"
        );
    }

    /// Immediate set_transform_3d on a 2D-marked node is rejected: the 3D
    /// transform's dimension disagrees with the marker.
    #[test]
    fn immediate_set_transform_on_2d_node_is_rejected() {
        let mut world = fresh_world();
        insert_test_dim_hooks(&mut world);
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        enter_world(&mut world, |_| {
            let status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(status, StatusCode::DimensionMismatch);

        })
        .expect("no world is bound");
        assert!(world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// A 3D-marked node still accepts a 3D transform insert.
    #[test]
    fn immediate_set_transform_on_3d_node_is_allowed() {
        let mut world = fresh_world();
        insert_test_dim_hooks(&mut world);
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        enter_world(&mut world, |_| {
            let status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(status, StatusCode::Ok);

        })
        .expect("no world is bound");
        assert!(world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .is_some());
    }

    /// Deferred set_transform_3d on a general node is rejected up front and
    /// enqueues nothing.
    #[test]
    fn deferred_set_transform_on_general_node_is_rejected_and_enqueues_nothing() {
        let mut world = fresh_world();
        insert_test_dim_hooks(&mut world);
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            let status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(status, StatusCode::DimensionMismatch);

            end_script_overlay();
            exit_deferred();
            assert!(
                take_commands().is_empty(),
                "a rejected deferred set_transform must not enqueue a command"
            );
        })
        .expect("no world is bound");
    }

    /// A deferred set_transform on a component-less entity returns Ok (queued),
    /// but a later get_transform still reports ComponentNotFound: read-through
    /// only merges the overlay over a *live* component.
    #[test]
    fn deferred_set_transform_on_missing_component_ok_but_get_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            let set_status =
                unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
            assert_eq!(set_status, StatusCode::Ok);

            let mut out = FfiTransform3D {
                position: FfiVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                rotation: FfiQuat {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 1.0,
                },
                scale: FfiVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            };
            let get_status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
            assert_eq!(get_status, StatusCode::ComponentNotFound);

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }
    #[test]
    fn teleport_rejects_wrong_dimension_without_a_command_or_reset() {
        for deferred in [false, true] {
            for dim in [
                crate::node_guard::DIMENSION_GENERAL,
                crate::node_guard::DIMENSION_2D,
            ] {
                let mut world = fresh_world();
                insert_test_dim_hooks(&mut world);
                let entity = spawn_dim(&mut world, dim);
                enter_world(&mut world, |_| {
                    if deferred {
                        enter_deferred();
                        begin_script_overlay();
                    }
                    assert_eq!(
                        unsafe {
                            acacia_entity_teleport_transform_3d(entity, &identity_ffi_transform())
                        },
                        StatusCode::DimensionMismatch
                    );
                    end_script_overlay();
                    exit_deferred();
                })
                .expect("no world is bound");
                assert!(take_commands().is_empty());
                assert!(world.get_resource::<acacia_ecs::TransformMotionResets>().is_none());
                assert!(world.get_component::<LocalTransform3D>(entity.into()).is_none());
            }
        }
    }

}
