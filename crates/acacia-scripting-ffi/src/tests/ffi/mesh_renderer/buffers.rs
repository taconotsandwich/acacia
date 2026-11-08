    #[test]
    fn skin_buffers_null_with_length_name_the_argument() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();

            // SAFETY: a null buffer with a length is rejected before it is read.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_matrices(entity, std::ptr::null(), 2)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "matrices: null pointer with length 2");

            // SAFETY: as above.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(entity, std::ptr::null(), 1)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "influences: null pointer with length 1");

            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                assert!(world.get_component::<SkinnedMeshRenderer3D>(e).is_none());
            });
        })
        .expect("no world is bound");
    }

    #[test]
    #[cfg(feature = "acacia-animation3d")]
    fn blend_shape_name_buffers_name_the_argument() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let handle = scope.with_mut(|world| spawn_loading_morph_entity(world, entity));
            assert!(handle.set_loaded(blink_and_smile_morph_data()));

            // SAFETY: a null name with a length is rejected before it is read.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    std::ptr::null(),
                    5,
                    0.5,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "name_ptr: null pointer with length 5");

            let mut name = [0u8; 4];
            // SAFETY: `name` holds four writable bytes; the negative length is rejected first.
            let written = unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_name(
                    entity,
                    0,
                    name.as_mut_ptr(),
                    -1,
                )
            };
            assert_eq!(written, FFI_ERROR_I32);
            assert_eq!(peek_last_error(), "out_buf: negative length -1");

            // A null name of length 0 is the empty name, which matches no target.
            let mut index = MaybeUninit::<i32>::uninit();
            // SAFETY: a zero-length name is never read.
            let status = unsafe {
                acacia_skinned_mesh_renderer_find_blend_shape(
                    entity,
                    std::ptr::null(),
                    0,
                    Some(&mut index),
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // SAFETY: the export returned Ok, so it wrote the slot.
            assert_eq!(unsafe { index.assume_init() }, -1);
        })
        .expect("no world is bound");
    }
