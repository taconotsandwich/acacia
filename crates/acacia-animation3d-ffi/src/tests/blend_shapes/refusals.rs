    /// The status of a count call and the refusal it leaves behind.
    fn count_refusal(entity: FfiEntity) -> (StatusCode, u8) {
        let mut count = 0_u32;
        let status =
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::from(&mut count));
        (status, acacia_skinned_mesh_renderer_blend_shape_last_error())
    }

    fn refused(status: StatusCode, error: BlendShapeError) -> (StatusCode, u8) {
        (status, error_byte(error))
    }

    #[test]
    fn a_refused_blend_shape_call_leaves_its_error_and_the_rust_text() {
        let mut world = setup_world();
        world.insert_resource(AssetServer::new());
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);

            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::ComponentNotFound, BlendShapeError::MissingRenderer)
            );
            assert_eq!(peek_last_error(), BlendShapeError::MissingRenderer.to_string());

            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::ComponentNotFound, BlendShapeError::MissingTargets)
            );

            scope.with_mut(|world| {
                world.add_component(
                    native_entity,
                    MorphTargetRef {
                        morphs: Handle::<MorphTargetData>::new(AssetId::NIL),
                    },
                );
            });
            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::ComponentNotFound, BlendShapeError::UnassignedTargets)
            );

            // An id the asset server has neither loaded nor a catalog entry for.
            let handle = Handle::<MorphTargetData>::new(AssetId::new());
            scope.with_mut(|world| {
                world
                    .get_component_mut::<MorphTargetRef>(native_entity)
                    .expect("the node has a morph target reference")
                    .morphs = handle.clone();
            });
            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::ComponentNotFound, BlendShapeError::UncatalogedTargets)
            );
            assert_eq!(peek_last_error(), BlendShapeError::UncatalogedTargets.to_string());
            let (status, state) = out_value(|out| {
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, out)
            });
            assert_eq!((status, state), (StatusCode::Ok, AssetState::Missing as u8));

            assert!(acacia_loader::engine::handle_set_loading(&handle));
            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::NotReady, BlendShapeError::TargetsLoading)
            );
            assert_eq!(
                acacia_skinned_mesh_renderer_blend_shape_last_error(),
                error_byte(BlendShapeError::TargetsLoading),
                "reading does not clear it"
            );

            assert!(acacia_loader::engine::handle_set_loaded(&handle, blink_and_smile_morph_data()));
            assert_eq!(count_refusal(entity), (StatusCode::Ok, NO_BLEND_SHAPE_ERROR));

            let unknown = b"Grin";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    unknown.as_ptr(),
                    unknown.len() as i32,
                    0.5,
                )
            };
            assert_eq!(
                (status, acacia_skinned_mesh_renderer_blend_shape_last_error()),
                refused(StatusCode::InvalidArgument, BlendShapeError::UnknownShape)
            );
            assert_eq!(peek_last_error(), BlendShapeError::UnknownShape.to_string());

            let status = acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 2, 0.5);
            assert_eq!(
                (status, acacia_skinned_mesh_renderer_blend_shape_last_error()),
                refused(StatusCode::InvalidArgument, BlendShapeError::IndexOutOfRange)
            );

            let status = acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 0, 1.5);
            assert_eq!(
                (status, acacia_skinned_mesh_renderer_blend_shape_last_error()),
                refused(StatusCode::InvalidArgument, BlendShapeError::WeightOutOfRange)
            );
            assert_eq!(peek_last_error(), BlendShapeError::WeightOutOfRange.to_string());

            // A failure that is no blend-shape refusal leaves none behind.
            assert_eq!(
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::null()),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_skinned_mesh_renderer_blend_shape_last_error(),
                NO_BLEND_SHAPE_ERROR
            );

            assert!(scope.with_mut(|world| world.despawn(native_entity)));
            assert_eq!(
                count_refusal(entity),
                refused(StatusCode::EntityDead, BlendShapeError::DeadNode)
            );
            assert_eq!(peek_last_error(), BlendShapeError::DeadNode.to_string());
        })
        .expect("no world is bound");
    }

    #[test]
    fn each_blend_shape_error_crosses_as_the_value_of_its_managed_member() {
        let managed_order = [
            BlendShapeError::DeadNode,
            BlendShapeError::MissingRenderer,
            BlendShapeError::MissingTargets,
            BlendShapeError::UnassignedTargets,
            BlendShapeError::UncatalogedTargets,
            BlendShapeError::TargetsLoading,
            BlendShapeError::TargetsUnreadable,
            BlendShapeError::TargetsWithoutData,
            BlendShapeError::UnknownShape,
            BlendShapeError::IndexOutOfRange,
            BlendShapeError::WeightOutOfRange,
        ];
        let bytes: Vec<u8> = managed_order.into_iter().map(error_byte).collect();
        assert_eq!(bytes, (0..=10).collect::<Vec<u8>>());
    }
