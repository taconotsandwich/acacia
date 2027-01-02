    #[test]
    fn skinned_mesh_renderer_blend_shape_weight_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            let morph_id = AssetId::new();
            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            scope.with_mut(|world| {
                world.add_component(
                    native_entity,
                    MorphTargetRef {
                        morphs: Handle::<MorphTargetData>::new(morph_id),
                    },
                );
            });

            let name = b"mouthSmileLeft";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    0.65,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            // SAFETY: the name is a live byte string of the length passed.
            let (status, weight) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::Ok);
            assert!((weight - 0.65).abs() < 1e-5);

            assert_eq!(
                acacia_skinned_mesh_renderer_clear_blend_shape_weights(entity),
                StatusCode::Ok
            );
            // SAFETY: the name is a live byte string of the length passed.
            let (status, weight) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(weight, 0.0);
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_rejects_invalid_blend_shape_weights() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            let morph_id = AssetId::new();
            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            scope.with_mut(|world| {
                world.add_component(
                    native_entity,
                    MorphTargetRef {
                        morphs: Handle::<MorphTargetData>::new(morph_id),
                    },
                );
            });

            let name = b"mouthSmileLeft";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    1.1,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    f32::NAN,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_index_queries_loaded_targets() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            let morph_id = AssetId::new();
            let morphs = engine::morph_target_data_new(
                1,
                vec![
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
            );
            let handle = Handle::<MorphTargetData>::new(morph_id);
            assert!(acacia_loader::engine::handle_set_loading(&handle));
            assert!(acacia_loader::engine::handle_set_loaded(&handle, morphs));
            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            scope.with_mut(|world| {
                world.add_component(native_entity, MorphTargetRef { morphs: handle })
            });

            let mut count = 0_u32;
            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::from(&mut count));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(count, 2);

            // SAFETY: a null buffer with length 0 is a size query and is never written.
            let required = unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_name(
                    entity,
                    1,
                    std::ptr::null_mut(),
                    0,
                )
            };
            assert_eq!(required, -5);
            assert_eq!(
                // SAFETY: a null `out_buf` is the size query the contract allows, so nothing is
                // written; index 4 names no blend shape and the export returns 0.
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
            // SAFETY: `name_buf` holds `name_buf.len()` writable bytes.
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

            // SAFETY: the name is a live byte string of the length passed.
            let (status, index) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_find_blend_shape(entity, b"Blink".as_ptr(), 5, out)
            });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(index, 0);

            let status = acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 1, 0.4);
            assert_eq!(status, StatusCode::Ok);
            let (status, weight) = out_value(|out| {
                acacia_skinned_mesh_renderer_get_blend_shape_weight_index(entity, 1, out)
            });
            assert_eq!(status, StatusCode::Ok);
            assert!((weight - 0.4).abs() < 1e-5);
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_name_errors_use_error_sentinel() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            assert_eq!(
                // SAFETY: the null `out_buf` is the contract's size-query case, so the export
                // writes nothing while refusing an entity that has no morph targets.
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
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_queries_report_not_ready_while_loading() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            let handle = Handle::<MorphTargetData>::new(AssetId::new());
            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            scope.with_mut(|world| {
                world.add_component(
                    native_entity,
                    MorphTargetRef {
                        morphs: handle.clone(),
                    },
                );
            });

            // Nothing has asked for the asset and no asset server can load it.
            let mut count = 0_u32;
            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::from(&mut count));
            assert_eq!(status, StatusCode::ComponentNotFound);
            assert_eq!(
                acacia_skinned_mesh_renderer_blend_shape_last_error(),
                blend_shapes::error_byte(BlendShapeError::UncatalogedTargets)
            );

            let mut state = 0_u8;
            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, Out::from(&mut state));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(state, AssetState::Missing as u8);

            // The load is in flight: the state a first-frame Start() observes.
            assert!(acacia_loader::engine::handle_set_loading(&handle));

            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::from(&mut count));
            assert_eq!(status, StatusCode::NotReady);
            // SAFETY: the name is a live byte string of the length passed.
            let (status, _) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_find_blend_shape(entity, b"Smile".as_ptr(), 5, out)
            });
            assert_eq!(status, StatusCode::NotReady);
            assert_eq!(
                acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 0, 0.5),
                StatusCode::NotReady
            );

            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, Out::from(&mut state));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(state, AssetState::Loading as u8);

            // The asset lands later in the frame, in Phase::PreRender.
            assert!(acacia_loader::engine::handle_set_loaded(&handle, engine::morph_target_data_new(
                1,
                vec![acacia_animation3d::MorphTarget {
                    name: "Smile".to_string(),
                    default_weight: 0.0,
                    position_deltas: vec![[0.2, 0.0, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                }],
            )));

            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::from(&mut count));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(count, 1);

            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, Out::from(&mut state));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(state, AssetState::Loaded as u8);
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_state_reports_missing_without_asset() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                world.add_component(native_entity, SkinnedMeshRenderer::default())
            });
            scope.with_mut(|world| {
                world.add_component(
                    native_entity,
                    MorphTargetRef {
                        morphs: Handle::<MorphTargetData>::new(AssetId::NIL),
                    },
                );
            });

            let mut state = 0_u8;
            let status =
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, Out::from(&mut state));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(state, AssetState::Missing as u8);
            assert_eq!(
                acacia_skinned_mesh_renderer_get_blend_shape_count(entity, Out::null()),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "out_count: null pointer");
            assert_eq!(
                acacia_skinned_mesh_renderer_get_blend_shape_state(entity, Out::null()),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "out_state: null pointer");
        })
        .expect("no world is bound");
    }

    fn blink_and_smile_morph_data() -> MorphTargetData {
        engine::morph_target_data_new(
            1,
            vec![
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
        )
    }

    /// An entity carrying a morph handle that has not resolved yet, plus the
    /// handle so the test can land the asset when it chooses.
    fn spawn_loading_morph_entity(world: &mut World, entity: FfiEntity) -> Handle<MorphTargetData> {
        let native_entity = acacia_core::Entity::from(entity);
        let handle = Handle::<MorphTargetData>::new(AssetId::new());
        assert!(acacia_loader::engine::handle_set_loading(&handle));
        world.add_component(native_entity, SkinnedMeshRenderer::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: handle.clone(),
            },
        );
        handle
    }

    #[test]
    fn skinned_mesh_renderer_rejects_unknown_blend_shape_names_once_loaded() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let handle = scope.with_mut(|world| spawn_loading_morph_entity(world, entity));

            // Nothing to check a name against yet, so the write is accepted.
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
            assert_eq!(status, StatusCode::Ok);

            assert!(acacia_loader::engine::handle_set_loaded(&handle, blink_and_smile_morph_data()));

            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    unknown.as_ptr(),
                    unknown.len() as i32,
                    0.5,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);

            // A typo used to read back as a contented 0.0, which is how it went
            // unnoticed in the first place.
            // SAFETY: the name is a live byte string of the length passed.
            let (status, _) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_weight(
                    entity,
                    unknown.as_ptr(),
                    unknown.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::InvalidArgument);

            let known = b"Smile";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    known.as_ptr(),
                    known.len() as i32,
                    0.75,
                )
            };
            assert_eq!(status, StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_weights_buffered_before_load_survive_it() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let native_entity = acacia_core::Entity::from(entity);
            let handle = scope.with_mut(|world| spawn_loading_morph_entity(world, entity));

            let name = b"Smile";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    0.25,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            // SAFETY: the name is a live byte string of the length passed.
            let (status, weight) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::Ok);
            assert!((weight - 0.25).abs() < 1e-5);

            assert!(acacia_loader::engine::handle_set_loaded(&handle, blink_and_smile_morph_data()));

            // SAFETY: the name is a live byte string of the length passed.
            let (status, weight) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_blend_shape_weight(
                    entity,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::Ok);
            assert!((weight - 0.25).abs() < 1e-5);

            // Animation owns MorphWeights and rewrites it whole every frame, so the
            // weight has to live in the scripted layer to reach the renderer.
            scope.with_mut(|world| {
                let scripted = world
                    .get_component::<ScriptedMorphWeights>(native_entity)
                    .expect("scripted layer should hold the weight");
                assert_eq!(scripted.get_weight("Smile"), Some(0.25));
            });
            scope.with_mut(|world| {
                assert!(world.get_component::<MorphWeights>(native_entity).is_none());
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_morph_binding_weights_check_the_signature() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let handle = scope.with_mut(|world| spawn_loading_morph_entity(world, entity));
            let signature = engine::morph_target_data_binding_signature(&blink_and_smile_morph_data());
            let stale = signature ^ 1;
            let name = b"Smile";

            // Before the asset lands there is no signature to disagree with, so the
            // write buffers like any other set made from Start().
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_morph_binding_weight(
                    entity,
                    stale,
                    name.as_ptr(),
                    name.len() as i32,
                    0.5,
                )
            };
            assert_eq!(status, StatusCode::Ok);

            assert!(acacia_loader::engine::handle_set_loaded(&handle, blink_and_smile_morph_data()));

            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_morph_binding_weight(
                    entity,
                    stale,
                    name.as_ptr(),
                    name.len() as i32,
                    0.5,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            // SAFETY: the name is a live byte string of the length passed.
            let (status, _) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_morph_binding_weight(
                    entity,
                    stale,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::InvalidArgument);

            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_morph_binding_weight(
                    entity,
                    signature,
                    name.as_ptr(),
                    name.len() as i32,
                    0.75,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            // SAFETY: the name is a live byte string of the length passed.
            let (status, weight) = out_value(|out| unsafe {
                acacia_skinned_mesh_renderer_get_morph_binding_weight(
                    entity,
                    signature,
                    name.as_ptr(),
                    name.len() as i32,
                    out,
                )
            });
            assert_eq!(status, StatusCode::Ok);
            assert!((weight - 0.75).abs() < 1e-5);

            let unknown = b"Grin";
            // SAFETY: the name is a live byte string of the length passed.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_morph_binding_weight(
                    entity,
                    signature,
                    unknown.as_ptr(),
                    unknown.len() as i32,
                    0.5,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }
