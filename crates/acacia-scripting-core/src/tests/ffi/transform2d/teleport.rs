mod teleport_tests {
    use super::*;
    use acacia_ecs::{Children, Parent, TransformMotionResets, WorldTransform2D};

    fn teleport_world() -> (World, FfiEntity) {
        let (mut world, entity) = setup();
        world.register_component::<WorldTransform2D>("WorldTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        (world, entity)
    }

    #[test]
    fn teleport_2d_preserves_immediate_and_deferred_command_order() {
        for deferred in [false, true] {
            let (mut world, entity) = teleport_world();
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }

                set_position(entity, 1.0, 0.0);
                let destination = sample_transform(10.0, 5.0);
                assert_eq!(acacia_transform2d_teleport(entity, Some(&destination)), StatusCode::Ok);
                assert_eq!(get_transform(entity), destination);
                set_position(entity, 11.0, 5.0);
                assert_eq!(get_position(entity).x, 11.0);

                end_script_overlay();
                exit_deferred();
            })
            .expect("no world is bound");
            assert_eq!(crate::script_commands::flush_core_commands(&mut world), StatusCode::Ok);
            world.propagate_transforms_2d();
            world.begin_transform_motion_frame();
            let native = acacia_core::Entity::from(entity);
            assert_eq!(
                world.resource::<TransformMotionResets>().get(native).unwrap().w_axis.x,
                10.0
            );
            assert_eq!(
                world.get_component::<WorldTransform2D>(native).unwrap().position().x,
                11.0
            );
            world.end_transform_motion_frame();
        }
    }

    #[test]
    fn invalid_2d_teleports_do_not_change_or_reset_the_entity() {
        let (mut world, entity) = teleport_world();
        enter_world(&mut world, |_| {
            assert_eq!(acacia_transform2d_teleport(entity, None), StatusCode::InvalidArgument);
            assert_eq!(get_position(entity).x, 0.0);
        })
        .expect("no world is bound");
        assert!(world.get_resource::<TransformMotionResets>().is_none());

        world.despawn(acacia_core::Entity::from(entity));
        enter_world(&mut world, |_| {
            assert_eq!(
                acacia_transform2d_teleport(entity, Some(&sample_transform(10.0, 0.0))),
                StatusCode::EntityDead
            );
        })
        .expect("no world is bound");
        assert!(take_commands().is_empty());
        assert!(world.get_resource::<TransformMotionResets>().is_none());
    }

    #[test]
    fn a_sealed_2d_teleport_is_refused_before_state_changes() {
        for deferred in [false, true] {
            let (mut world, entity) = teleport_world();
            let native = acacia_core::Entity::from(entity);
            world.propagate_transforms_2d();
            let original_local = *world.get_component::<Transform2D>(native).unwrap();
            let original_global = *world.get_component::<WorldTransform2D>(native).unwrap();
            world.begin_transform_motion_frame();
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                assert_eq!(
                    acacia_transform2d_teleport(entity, Some(&sample_transform(10.0, 0.0))),
                    StatusCode::NotReady
                );
                assert!(crate::script_commands::overlay_get_2d(native).is_none());
                assert!(take_commands().is_empty());
                assert!(crate::error_buffer::peek_last_error().contains("render motion snapshot is in use"));
                end_script_overlay();
                exit_deferred();
            })
            .expect("no world is bound");
            assert_eq!(*world.get_component::<Transform2D>(native).unwrap(), original_local);
            assert_eq!(
                *world.get_component::<WorldTransform2D>(native).unwrap(),
                original_global
            );
            assert!(world.resource::<TransformMotionResets>().get(native).is_none());
            world.end_transform_motion_frame();
        }
    }

    #[test]
    fn a_2d_teleport_sealed_before_flush_reports_failure_without_residue() {
        let (mut world, entity) = teleport_world();
        let native = acacia_core::Entity::from(entity);
        world.propagate_transforms_2d();
        let original = *world.get_component::<Transform2D>(native).unwrap();
        let original_global = *world.get_component::<WorldTransform2D>(native).unwrap();
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();
            assert_eq!(
                acacia_transform2d_teleport(entity, Some(&sample_transform(10.0, 0.0))),
                StatusCode::Ok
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
        assert_eq!(*world.get_component::<Transform2D>(native).unwrap(), original);
        assert_eq!(
            *world.get_component::<WorldTransform2D>(native).unwrap(),
            original_global
        );
        assert!(world.resource::<TransformMotionResets>().get(native).is_none());
        world.end_transform_motion_frame();
    }
}
