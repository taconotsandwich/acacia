    #[test]
    fn skin_buffers_null_with_length_name_the_argument() {
    crate::register();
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
                acacia_skinned_mesh_renderer_set_skin_influences(entity, std::ptr::null(), 3, std::ptr::null(), 0)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "counts: null pointer with length 3");

            let counts = [1_u8];
            // SAFETY: as above; `counts` holds one byte.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(entity, counts.as_ptr(), 1, std::ptr::null(), 1)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "influences: null pointer with length 1");

            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                assert!(world.get_component::<SkinnedMeshRenderer>(e).is_none());
            });
        })
        .expect("no world is bound");
    }

