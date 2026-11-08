    fn cut_view_key(entity: acacia_core::Entity, target: u64) -> acacia_render::ViewKey {
        acacia_render::ViewKey {
            camera: Some(entity),
            kind: Some(acacia_render::CameraSourceKind::Camera3D),
            target: acacia_render::ViewTarget::Texture(target),
        }
    }

    fn cut_view_shape() -> acacia_render::ViewShape {
        acacia_render::ViewShape {
            render_size: (64, 64),
            output_size: (64, 64),
            renderer: None,
        }
    }

    #[test]
    fn camera_cut_immediately_wakes_all_its_outputs_without_changing_camera_data() {
        use acacia_render::ViewHistoryStore;
        reset_dispatch_state();
        let mut world = setup_world();
        let camera = world.spawn();
        let other = world.spawn();
        world.add_component(camera, camera_from_ffi(perspective_camera(0.7, 4)).unwrap());
        world.add_component(other, acacia_render3d::Camera3D::default());
        let keys = [
            cut_view_key(camera, 1),
            cut_view_key(camera, 2),
            cut_view_key(other, 3),
        ];
        let mut pool = acacia_gpu::TexturePool::new();
        let mut store = ViewHistoryStore::default();
        for &key in &keys {
            store.begin(key, cut_view_shape(), Some(glam::Mat4::IDENTITY), &mut pool);
        }
        store.end_frame(&mut pool);
        assert!(!store.needs_more_frames());
        world.insert_resource(store);
        enter_world(&mut world, |scope| {
            assert_eq!(acacia_camera3d_cut(camera.into()), StatusCode::Ok);
            assert_eq!(acacia_camera3d_cut(camera.into()), StatusCode::Ok);
            assert_eq!(get_cam(camera.into()).fov, 0.7);
            assert_eq!(get_cam(camera.into()).priority, 4);
            assert!(crate::domain_commands::take_domain_commands().is_empty());
            scope.with_mut(|world| {
                let store = world.resource_mut::<ViewHistoryStore>();
                assert!(store.needs_more_frames());
                for (index, &key) in keys.iter().enumerate() {
                    let history =
                        store.begin(key, cut_view_shape(), Some(glam::Mat4::IDENTITY), &mut pool);
                    assert_eq!(history.frame_index(), u64::from(index == 2));
                }
            });
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_cut_refuses_invalid_calls_before_queueing_or_touching_history() {
        reset_dispatch_state();
        assert_eq!(acacia_camera3d_cut(FfiEntity(0)), StatusCode::InternalError);
        let mut world = setup_world();
        let missing = world.spawn();
        let dead = world.spawn();
        world.despawn(dead);
        let camera = world.spawn();
        world.add_component(camera, acacia_render3d::Camera3D::default());
        let mut store = acacia_render::ViewHistoryStore::default();
        let mut pool = acacia_gpu::TexturePool::new();
        store.begin(cut_view_key(camera, 1), cut_view_shape(), None, &mut pool);
        store.end_frame(&mut pool);
        world.insert_resource(store);
        enter_world(&mut world, |scope| {
            for deferred in [false, true] {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                assert_eq!(acacia_camera3d_cut(dead.into()), StatusCode::EntityDead);
                assert_eq!(
                    acacia_camera3d_cut(missing.into()),
                    StatusCode::ComponentNotFound
                );
                assert!(crate::domain_commands::take_domain_commands().is_empty());
                scope.with_mut(|world| {
                    assert!(
                        !world
                            .resource::<acacia_render::ViewHistoryStore>()
                            .needs_more_frames()
                    );
                });
                if deferred {
                    end_script_overlay();
                    exit_deferred();
                }
            }
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_cut_deferred_accepts_a_pending_camera_without_overwriting_its_overlay() {
        reset_dispatch_state();
        let mut world = setup_world();
        let camera = world.spawn();
        let entity = FfiEntity::from(camera);
        enter_world(&mut world, |scope| {
            enter_deferred();
            begin_script_overlay();
            let data = perspective_camera(1.2, 8);
            assert_eq!(
                acacia_camera3d_set(entity, Some(&data)),
                StatusCode::Ok
            );
            assert_eq!(acacia_camera3d_cut(entity), StatusCode::Ok);
            scope.with_mut(|world| {
                assert!(
                    world
                        .get_component::<acacia_render3d::Camera3D>(camera)
                        .is_none()
                );
            });
            assert_eq!(
                acacia_scripting_core::script_commands::overlay_get_camera(camera)
                    .unwrap()
                    .fov,
                1.2
            );
            end_script_overlay();
            exit_deferred();
            scope.with_mut(crate::domain_commands::flush_domain_commands);
            assert_eq!(get_cam(entity).fov, 1.2);
            assert_eq!(get_cam(entity).priority, 8);
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }

    #[test]
    fn camera_cut_uses_the_final_same_frame_transform_with_either_queue_flush_order() {
        use acacia_render::ViewHistoryStore;
        use acacia_scripting_core::ffi::transform3d::acacia_entity_set_transform_3d;
        for order in 0..3 {
            reset_dispatch_state();
            let mut world = setup_world();
            world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
            let camera = world.spawn();
            world.add_component(camera, acacia_render3d::Camera3D::default());
            world.add_component(camera, acacia_ecs::LocalTransform3D::default());
            let key = cut_view_key(camera, 1);
            let mut pool = acacia_gpu::TexturePool::new();
            let mut store = ViewHistoryStore::default();
            store.begin(key, cut_view_shape(), Some(glam::Mat4::IDENTITY), &mut pool);
            store.end_frame(&mut pool);
            world.insert_resource(store);
            enter_world(&mut world, |scope| {
                if order > 0 {
                    enter_deferred();
                    begin_script_overlay();
                }
                let transform = |x| {
                    acacia_scripting_core::FfiTransform3D::from(acacia_ecs::LocalTransform3D {
                        position: glam::Vec3::new(x, 0.0, 0.0),
                        ..Default::default()
                    })
                };
                assert_eq!(
                    // SAFETY: the argument is a live, readable `FfiTransform3D`.
                    unsafe { acacia_entity_set_transform_3d(camera.into(), &transform(1.0)) },
                    StatusCode::Ok
                );
                assert_eq!(acacia_camera3d_cut(camera.into()), StatusCode::Ok);
                assert_eq!(
                    // SAFETY: the argument is a live, readable `FfiTransform3D`.
                    unsafe { acacia_entity_set_transform_3d(camera.into(), &transform(42.0)) },
                    StatusCode::Ok
                );
                scope.with_mut(|world| {
                    if order > 0 {
                        end_script_overlay();
                        exit_deferred();
                        if order == 2 {
                            crate::domain_commands::flush_domain_commands(world);
                        }
                        acacia_scripting_core::script_commands::flush_core_commands(world);
                        if order == 1 {
                            crate::domain_commands::flush_domain_commands(world);
                        }
                    }
                });
                let final_position = scope.with_mut(|world| {
                    world
                        .get_component::<acacia_ecs::LocalTransform3D>(camera)
                        .unwrap()
                        .position
                });
                assert_eq!(final_position.x, 42.0);
                let final_pose = Some(glam::Mat4::from_translation(final_position));
                scope.with_mut(|world| {
                    let store = world.resource_mut::<ViewHistoryStore>();
                    let cut = store.begin(key, cut_view_shape(), final_pose, &mut pool);
                    assert_eq!(cut.frame_index(), 0);
                    assert_eq!(cut.previous_view_projection(), None);
                    store.end_frame(&mut pool);
                    let next = store.begin(key, cut_view_shape(), final_pose, &mut pool);
                    assert_eq!(next.frame_index(), 1);
                    assert_eq!(next.previous_view_projection(), final_pose);
                });
                reset_dispatch_state();
            })
            .expect("no world is bound");
        }
    }
