    #[test]
    fn camera_get_null_out_names_the_slot() {
    crate::register();
        let status = acacia_camera3d_get(FfiEntity(1), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
    }

    #[test]
    fn world_to_screen_null_point_names_the_input_before_the_out() {
    crate::register();
        let mut out = FfiVec3::from(glam::Vec3::NAN);
        let status =
            acacia_camera3d_world_to_screen(FfiEntity(1), None, 800.0, 600.0, Out::from(&mut out));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "world_point: null pointer");
    }

    #[test]
    fn screen_point_to_ray_null_direction_names_the_second_out() {
    crate::register();
        let mut origin = FfiVec3::from(glam::Vec3::NAN);
        let status = acacia_camera3d_screen_point_to_ray(
            FfiEntity(1),
            0.0,
            0.0,
            800.0,
            600.0,
            Out::from(&mut origin),
            Out::null(),
        );
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_direction: null pointer");
    }
