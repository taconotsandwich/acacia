mod teleport_tests {
    use super::*;
    use acacia_ecs::{Children, GlobalTransform3D, Parent, TransformMotionResets};

    fn teleport_world() -> (World, FfiEntity) {
        let (mut world, entity) = setup();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        (world, entity)
    }

    #[test]
    fn teleport_preserves_immediate_and_deferred_command_order() {
        for deferred in [false, true] {
            let (mut world, entity) = teleport_world();
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }

                set_position(entity, 1.0, 0.0, 0.0);
                let destination = sample_transform(10.0, 0.0, 0.0);
                assert_eq!(
                    unsafe { acacia_entity_teleport_transform_3d(entity, &destination) },
                    StatusCode::Ok
                );
                assert_eq!(get_transform(entity), destination);
                set_position(entity, 11.0, 0.0, 0.0);
                assert_eq!(get_position(entity).x, 11.0);

                end_script_overlay();
                exit_deferred();
            })
            .expect("no world is bound");
            assert_eq!(
                crate::script_commands::flush_core_commands(&mut world),
                StatusCode::Ok
            );
            world.propagate_transforms_3d();
            world.begin_transform_motion_frame();
            let entity = acacia_core::Entity::from(entity);
            assert_eq!(
                world
                    .resource::<TransformMotionResets>()
                    .get(entity)
                    .unwrap()
                    .w_axis
                    .x,
                10.0
            );
            assert_eq!(
                world
                    .get_component::<GlobalTransform3D>(entity)
                    .unwrap()
                    .position
                    .x,
                11.0
            );
            world.end_transform_motion_frame();
        }
    }

    #[test]
    fn an_equal_pose_teleport_still_publishes_a_reset() {
        for deferred in [false, true] {
            let (mut world, entity) = teleport_world();
            let destination = sample_transform(10.0, 0.0, 0.0);
            world.add_component(
                acacia_core::Entity::from(entity),
                LocalTransform3D::from(destination),
            );
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                assert_eq!(
                    unsafe { acacia_entity_teleport_transform_3d(entity, &destination) },
                    StatusCode::Ok
                );
                end_script_overlay();
                exit_deferred();
            })
            .expect("no world is bound");
            assert_eq!(
                crate::script_commands::flush_core_commands(&mut world),
                StatusCode::Ok
            );
            world.begin_transform_motion_frame();
            assert_eq!(
                world
                    .resource::<TransformMotionResets>()
                    .get(acacia_core::Entity::from(entity))
                    .unwrap()
                    .w_axis
                    .x,
                10.0
            );
        }
    }

    #[test]
    fn invalid_teleports_do_not_change_or_reset_the_entity() {
        let (mut world, entity) = teleport_world();
        enter_world(&mut world, |_| {
            assert_eq!(
                unsafe { acacia_entity_teleport_transform_3d(entity, std::ptr::null()) },
                StatusCode::InvalidArgument
            );
            assert_eq!(get_position(entity).x, 0.0);
        })
        .expect("no world is bound");
        assert!(world.get_resource::<TransformMotionResets>().is_none());

        world.despawn(acacia_core::Entity::from(entity));
        enter_world(&mut world, |_| {
            assert_eq!(
                unsafe {
                    acacia_entity_teleport_transform_3d(entity, &sample_transform(10.0, 0.0, 0.0))
                },
                StatusCode::EntityDead
            );
        })
        .expect("no world is bound");
        assert!(take_commands().is_empty());
        assert!(world.get_resource::<TransformMotionResets>().is_none());
    }
    #[test]
    fn a_sealed_teleport_is_refused_before_immediate_or_deferred_state_changes() {
        for deferred in [false, true] {
            let (mut world, entity) = teleport_world();
            let native = acacia_core::Entity::from(entity);
            world.propagate_transforms_3d();
            let original_local = *world.get_component::<LocalTransform3D>(native).unwrap();
            let original_global = *world.get_component::<GlobalTransform3D>(native).unwrap();
            world.begin_transform_motion_frame();
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                assert_eq!(
                    unsafe {
                        acacia_entity_teleport_transform_3d(
                            entity,
                            &sample_transform(10.0, 0.0, 0.0),
                        )
                    },
                    StatusCode::NotReady,
                );
                assert_eq!(get_transform(entity), FfiTransform3D::from(original_local));
                assert!(crate::script_commands::overlay_get(native).is_none());
                assert!(take_commands().is_empty());
                assert!(
                    crate::error_buffer::peek_last_error()
                        .contains("render motion snapshot is in use")
                );
                end_script_overlay();
                exit_deferred();
            })
            .expect("no world is bound");
            assert_eq!(
                *world.get_component::<LocalTransform3D>(native).unwrap(),
                original_local
            );
            assert_eq!(
                *world.get_component::<GlobalTransform3D>(native).unwrap(),
                original_global
            );
            assert!(
                world
                    .resource::<TransformMotionResets>()
                    .get(native)
                    .is_none()
            );
            world.end_transform_motion_frame();
            world
                .teleport_transform_3d(
                    native,
                    LocalTransform3D::from(sample_transform(10.0, 0.0, 0.0)),
                )
                .unwrap();
            world.begin_transform_motion_frame();
            assert_eq!(
                world
                    .resource::<TransformMotionResets>()
                    .get(native)
                    .unwrap()
                    .w_axis
                    .x,
                10.0
            );
        }
    }

    #[test]
    fn a_teleport_that_becomes_sealed_before_flush_reports_failure_without_residue() {
        let (mut world, entity) = teleport_world();
        let native = acacia_core::Entity::from(entity);
        world.propagate_transforms_3d();
        let original = *world.get_component::<LocalTransform3D>(native).unwrap();
        let original_global = *world.get_component::<GlobalTransform3D>(native).unwrap();
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();
            assert_eq!(
                unsafe {
                    acacia_entity_teleport_transform_3d(entity, &sample_transform(10.0, 0.0, 0.0))
                },
                StatusCode::Ok,
            );
            assert_eq!(get_position(entity).x, 10.0);
            end_script_overlay();
            exit_deferred();
        })
        .expect("no world is bound");

        world.begin_transform_motion_frame();
        assert_eq!(
            crate::script_commands::flush_core_commands(&mut world),
            StatusCode::NotReady
        );
        assert!(crate::script_fatal::is_pending());
        crate::script_fatal::clear();
        assert!(take_commands().is_empty());
        assert_eq!(
            *world.get_component::<LocalTransform3D>(native).unwrap(),
            original
        );
        assert_eq!(
            *world.get_component::<GlobalTransform3D>(native).unwrap(),
            original_global
        );
        assert!(
            world
                .resource::<TransformMotionResets>()
                .get(native)
                .is_none()
        );
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();
            assert_eq!(get_position(entity).x, original.position.x);
            assert!(crate::script_commands::overlay_get(native).is_none());
            end_script_overlay();
            exit_deferred();
        })
        .expect("no world is bound");
        world.end_transform_motion_frame();
        world.begin_transform_motion_frame();
        assert!(
            world
                .resource::<TransformMotionResets>()
                .get(native)
                .is_none()
        );
    }
}
