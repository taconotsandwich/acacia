    #[test]
    fn decal_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let decal = FfiDecal {
            material: *uuid.as_bytes(),
            enabled: 1,
            priority: 7,
            layer_mask: 0b1010,
            channels: (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits(),
        };

        let status = unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiDecal {
            material: [0u8; 16],
            enabled: 0,
            priority: 0,
            layer_mask: 0,
            channels: 0,
        };
        let status = unsafe { acacia_decal_get(entity, &mut out as *mut FfiDecal) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.enabled, 1);
        assert_eq!(out.priority, 7);
        assert_eq!(out.layer_mask, 0b1010);
        assert_eq!(
            out.channels,
            (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits()
        );

        clear_world_ptr();
    }

    #[test]
    fn decal_set_rejects_invalid_bool_and_channels() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut decal = FfiDecal {
            material: *uuid::Uuid::new_v4().as_bytes(),
            enabled: 2,
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALBEDO.bits(),
        };
        assert_eq!(
            unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) },
            StatusCode::InvalidArgument
        );

        decal.enabled = 1;
        decal.channels = DecalChannels::ALL.bits() | 0b1000;
        assert_eq!(
            unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn billboard_renderer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let billboard = FfiBillboardRenderer {
            material: *uuid.as_bytes(),
            size_x: 2.0,
            size_y: 3.0,
            sort_order: 9,
            enabled: 1,
            sort_layer: 4,
        };

        let status = unsafe {
            acacia_billboard_renderer_set(entity, &billboard as *const FfiBillboardRenderer)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBillboardRenderer {
            material: [0u8; 16],
            size_x: 0.0,
            size_y: 0.0,
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
        };
        let status =
            unsafe { acacia_billboard_renderer_get(entity, &mut out as *mut FfiBillboardRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.size_x, 2.0);
        assert_eq!(out.size_y, 3.0);
        assert_eq!(out.sort_order, 9);
        assert_eq!(out.enabled, 1);
        assert_eq!(out.sort_layer, 4);

        clear_world_ptr();
    }

    #[test]
    fn billboard_renderer_set_rejects_invalid_bool_and_size() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut billboard = FfiBillboardRenderer {
            material: *uuid::Uuid::new_v4().as_bytes(),
            size_x: 1.0,
            size_y: 1.0,
            sort_order: 0,
            enabled: 9,
            sort_layer: 0,
        };
        assert_eq!(
            unsafe {
                acacia_billboard_renderer_set(entity, &billboard as *const FfiBillboardRenderer)
            },
            StatusCode::InvalidArgument
        );

        billboard.enabled = 1;
        billboard.size_x = -1.0;
        assert_eq!(
            unsafe {
                acacia_billboard_renderer_set(entity, &billboard as *const FfiBillboardRenderer)
            },
            StatusCode::InvalidArgument
        );

        billboard.size_x = f32::NAN;
        assert_eq!(
            unsafe {
                acacia_billboard_renderer_set(entity, &billboard as *const FfiBillboardRenderer)
            },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_mesh_renderer_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_no_world() {
        clear_world_ptr();
        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status =
            unsafe { acacia_mesh_renderer_get(FfiEntity(1), &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::InternalError);
    }
