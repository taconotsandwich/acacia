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

            let status = acacia_decal_set(entity, Some(&decal));
            assert_eq!(status, StatusCode::Ok);

            let mut out = MaybeUninit::<FfiDecal>::uninit();
            let status = acacia_decal_get(entity, Some(&mut out));
            assert_eq!(status, StatusCode::Ok);
            // SAFETY: the export returned Ok, so it wrote the slot.
            let out = unsafe { out.assume_init() };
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
            assert_eq!(acacia_decal_set(entity, Some(&decal)), StatusCode::InvalidArgument);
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

            let status = acacia_billboard_renderer_set(entity, Some(&billboard));
            assert_eq!(status, StatusCode::Ok);

            let mut out = MaybeUninit::<FfiBillboardRenderer>::uninit();
            let status = acacia_billboard_renderer_get(entity, Some(&mut out));
            assert_eq!(status, StatusCode::Ok);
            // SAFETY: the export returned Ok, so it wrote the slot.
            let out = unsafe { out.assume_init() };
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
                acacia_billboard_renderer_set(entity, Some(&billboard)),
                StatusCode::InvalidArgument
            );

            billboard.size_x = f32::NAN;
            assert_eq!(
                acacia_billboard_renderer_set(entity, Some(&billboard)),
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
            let status = acacia_mesh_renderer_get(entity, None);
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "out: null pointer");

            let status = acacia_mesh_renderer_set(entity, None);
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "data: null pointer");
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_dead_entity() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

            let mut out = MaybeUninit::<FfiMeshRenderer>::uninit();
            let status = acacia_mesh_renderer_get(entity, Some(&mut out));
            assert_eq!(status, StatusCode::EntityDead);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_no_world() {
        let mut out = MaybeUninit::<FfiMeshRenderer>::uninit();
        let status = acacia_mesh_renderer_get(FfiEntity(1), Some(&mut out));
        assert_eq!(status, StatusCode::InternalError);
    }
