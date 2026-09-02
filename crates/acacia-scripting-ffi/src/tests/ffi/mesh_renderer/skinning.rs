    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_blend_shape_weight_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        world.add_component(native_entity, SkinnedMeshRenderer3D::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: Handle::<MorphTargetData>::new(morph_id),
            },
        );

        let name = b"mouthSmileLeft";
        let status = unsafe {
            acacia_skinned_mesh_renderer_set_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                0.65,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut weight = 0.0f32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!((weight - 0.65).abs() < 1e-5);

        assert_eq!(
            acacia_skinned_mesh_renderer_clear_blend_shape_weights(entity),
            StatusCode::Ok
        );
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(weight, 0.0);

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_rejects_invalid_blend_shape_weights() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        world.add_component(native_entity, SkinnedMeshRenderer3D::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: Handle::<MorphTargetData>::new(morph_id),
            },
        );

        let name = b"mouthSmileLeft";
        let status = unsafe {
            acacia_skinned_mesh_renderer_set_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                1.1,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        let status = unsafe {
            acacia_skinned_mesh_renderer_set_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                f32::NAN,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_blend_shape_index_queries_loaded_targets() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        let morphs = MorphTargetData {
            vertex_count: 1,
            targets: vec![
                acacia_animation3d::MorphTarget {
                    name: "Blink".to_string(),
                    default_weight: 0.0,
                    position_deltas: vec![[0.0, 0.1, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
                acacia_animation3d::MorphTarget {
                    name: "Smile".to_string(),
                    default_weight: 0.0,
                    position_deltas: vec![[0.2, 0.0, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
            ],
        };
        let handle = Handle::<MorphTargetData>::new(morph_id);
        assert!(handle.set_loading());
        assert!(handle.set_loaded(morphs));
        world.add_component(native_entity, SkinnedMeshRenderer3D::default());
        world.add_component(native_entity, MorphTargetRef { morphs: handle });

        let mut count = 0u32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, &mut count as *mut u32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 2);

        let required = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_name(entity, 1, std::ptr::null_mut(), 0)
        };
        assert_eq!(required, -5);
        assert_eq!(
            unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_name(
                    entity,
                    4,
                    std::ptr::null_mut(),
                    0,
                )
            },
            0
        );
        let mut name_buf = [0u8; 8];
        let written = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_name(
                entity,
                1,
                name_buf.as_mut_ptr(),
                name_buf.len() as i32,
            )
        };
        assert_eq!(written, 5);
        assert_eq!(&name_buf[..written as usize], b"Smile");

        let mut index = -2i32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_find_blend_shape(
                entity,
                b"Blink".as_ptr(),
                5,
                &mut index as *mut i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(index, 0);

        let status = acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 1, 0.4);
        assert_eq!(status, StatusCode::Ok);
        let mut weight = 0.0f32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
                entity,
                1,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!((weight - 0.4).abs() < 1e-5);

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_blend_shape_name_errors_use_error_sentinel() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(
            unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_name(
                    entity,
                    0,
                    std::ptr::null_mut(),
                    0,
                )
            },
            FFI_ERROR_I32
        );

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_blend_shape_queries_report_not_ready_while_loading() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let handle = Handle::<MorphTargetData>::new(AssetId::new());
        world.add_component(native_entity, SkinnedMeshRenderer3D::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: handle.clone(),
            },
        );

        // Frame zero, before anything has asked for the asset.
        let mut count = 7u32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, &mut count as *mut u32)
        };
        assert_eq!(status, StatusCode::NotReady);

        let mut state = u8::MAX;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_state(entity, &mut state as *mut u8)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, HandleState::NotLoaded as u8);

        // The load is in flight: the state a first-frame Start() observes.
        assert!(handle.set_loading());

        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, &mut count as *mut u32)
        };
        assert_eq!(status, StatusCode::NotReady);
        let mut index = -2i32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_find_blend_shape(
                entity,
                b"Smile".as_ptr(),
                5,
                &mut index as *mut i32,
            )
        };
        assert_eq!(status, StatusCode::NotReady);
        assert_eq!(
            acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 0, 0.5),
            StatusCode::NotReady
        );

        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_state(entity, &mut state as *mut u8)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, HandleState::Loading as u8);

        // The asset lands later in the frame, in Phase::PreRender.
        assert!(handle.set_loaded(MorphTargetData {
            vertex_count: 1,
            targets: vec![acacia_animation3d::MorphTarget {
                name: "Smile".to_string(),
                default_weight: 0.0,
                position_deltas: vec![[0.2, 0.0, 0.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0]],
            }],
        }));

        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, &mut count as *mut u32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 1);

        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_state(entity, &mut state as *mut u8)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, HandleState::Loaded as u8);

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn skinned_mesh_renderer_blend_shape_state_reports_missing_without_asset() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        world.add_component(native_entity, SkinnedMeshRenderer3D::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: Handle::<MorphTargetData>::new(AssetId::NIL),
            },
        );

        let mut state = u8::MAX;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_state(entity, &mut state as *mut u8)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, HandleState::Missing as u8);
        assert_eq!(
            unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, std::ptr::null_mut())
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, std::ptr::null_mut())
            },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }
