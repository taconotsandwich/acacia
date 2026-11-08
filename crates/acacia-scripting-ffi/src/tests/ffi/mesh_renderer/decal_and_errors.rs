    #[test]
    fn decal_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let uuid = uuid::Uuid::new_v4();
            let decal = FfiDecal {
                material: *uuid.as_bytes(),
                priority: 7,
                layer_mask: 0b1010,
                channels: (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits(),
            };

            let status = unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) };
            assert_eq!(status, StatusCode::Ok);

            let mut out = FfiDecal {
                material: [0u8; 16],
                priority: 0,
                layer_mask: 0,
                channels: 0,
            };
            let status = unsafe { acacia_decal_get(entity, &mut out as *mut FfiDecal) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out.material, *uuid.as_bytes());
            assert_eq!(out.priority, 7);
            assert_eq!(out.layer_mask, 0b1010);
            assert_eq!(
                out.channels,
                (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits()
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn decal_set_rejects_invalid_channels() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let mut decal = FfiDecal {
                material: *uuid::Uuid::new_v4().as_bytes(),
                priority: 0,
                layer_mask: u32::MAX,
                channels: DecalChannels::ALBEDO.bits(),
            };
            decal.channels = DecalChannels::ALL.bits() | 0b1000;
            assert_eq!(
                unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) },
                StatusCode::InvalidArgument
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn billboard_renderer_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let uuid = uuid::Uuid::new_v4();
            let billboard = FfiBillboardRenderer {
                material: *uuid.as_bytes(),
                size_x: 2.0,
                size_y: 3.0,
                sort_order: 9,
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
                sort_layer: 0,
            };
            let status = unsafe {
                acacia_billboard_renderer_get(entity, &mut out as *mut FfiBillboardRenderer)
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out.material, *uuid.as_bytes());
            assert_eq!(out.size_x, 2.0);
            assert_eq!(out.size_y, 3.0);
            assert_eq!(out.sort_order, 9);
            assert_eq!(out.sort_layer, 4);
        })
        .expect("no world is bound");
    }

    #[test]
    fn billboard_renderer_set_rejects_invalid_size() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let mut billboard = FfiBillboardRenderer {
                material: *uuid::Uuid::new_v4().as_bytes(),
                size_x: 1.0,
                size_y: 1.0,
                sort_order: 0,
                sort_layer: 0,
            };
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
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_null_ptr() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let status = unsafe { acacia_mesh_renderer_get(entity, std::ptr::null_mut()) };
            assert_eq!(status, StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_dead_entity() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

            let mut out = FfiMeshRenderer {
                material: [0u8; 16],
                sort_order: 0,
                sort_layer: 0,
                casts_shadows: 0,
                global_illumination: 1,
                lightmap_scale: 2.5,
            };
            let status =
                unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
            assert_eq!(status, StatusCode::EntityDead);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_no_world() {
        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            sort_layer: 0,
            casts_shadows: 0,
            global_illumination: 1,
            lightmap_scale: 2.5,
        };
        let status =
            unsafe { acacia_mesh_renderer_get(FfiEntity(1), &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::InternalError);
    }
