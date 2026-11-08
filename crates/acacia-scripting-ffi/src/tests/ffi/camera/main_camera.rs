    #[test]
    fn get_main_null_ptr() {
        let status = acacia_camera3d_get_main(None);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn get_main_no_world() {
        let mut out = MaybeUninit::<FfiEntity>::uninit();
        let status = acacia_camera3d_get_main(Some(&mut out));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_main_no_cameras() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let mut out = MaybeUninit::<FfiEntity>::uninit();
            let status = acacia_camera3d_get_main(Some(&mut out));
            assert_eq!(status, StatusCode::ComponentNotFound);
        })
        .expect("no world is bound");
    }

    /// A camera the renderer could draw with: it carries a world transform.
    fn spawn_camera(world: &mut World, priority: i32, enabled: u8) -> FfiEntity {
        let entity = cross_world(world, || acacia_entity_create());
        let camera = FfiCamera3D {
            fov: 1.0,
            near: 0.1,
            far: 100.0,
            priority,
            projection_type: FfiProjectionType::PERSPECTIVE,
            ..Default::default()
        };
        cross_world(world, || acacia_camera3d_set(entity, Some(&camera)));
        world.set_component_enabled::<acacia_render3d::Camera3D>(entity.into(), enabled != 0);
        world.add_component(
            acacia_core::Entity::from(entity),
            acacia_ecs::GlobalTransform3D::identity(),
        );
        entity
    }

    fn main_camera() -> FfiEntity {
        let mut out = MaybeUninit::<FfiEntity>::uninit();
        let status = acacia_camera3d_get_main(Some(&mut out));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        unsafe { out.assume_init() }
    }

    #[test]
    fn get_main_picks_highest_priority() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            scope.with_mut(|world| spawn_camera(world, 1, 1));
            let high = scope.with_mut(|world| spawn_camera(world, 10, 1));

            assert_eq!(main_camera(), high);
        })
        .expect("no world is bound");
    }

    #[test]
    fn get_main_skips_disabled() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            scope.with_mut(|world| spawn_camera(world, 100, 0));
            let enabled = scope.with_mut(|world| spawn_camera(world, 1, 1));

            assert_eq!(main_camera(), enabled);
        })
        .expect("no world is bound");
    }

    #[test]
    fn get_main_skips_inactive() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let inactive = scope.with_mut(|world| spawn_camera(world, 100, 1));
            scope.with_mut(|world| world.set_active(acacia_core::Entity::from(inactive), false));
            let active = scope.with_mut(|world| spawn_camera(world, 1, 1));

            assert_eq!(main_camera(), active);
        })
        .expect("no world is bound");
    }
