    #[test]
    fn mesh_renderer_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();

            let uuid = uuid::Uuid::new_v4();
            let mr = FfiMeshRenderer {
                material: *uuid.as_bytes(),
                sort_order: 42,
                sort_layer: 3,
                casts_shadows: 1,
                global_illumination: 1,
                lightmap_scale: 2.5,
            };

            let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
            assert_eq!(status, StatusCode::Ok);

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
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out.material, *uuid.as_bytes());
            assert_eq!(out.sort_layer, 3);
            assert_eq!(out.sort_order, 42);
            assert_eq!(out.casts_shadows, 1);
            assert_eq!(out.global_illumination, 1);
            assert_eq!(out.lightmap_scale, 2.5);
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_mesh_renderer_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let material = uuid::Uuid::new_v4();
            let mr = FfiMeshRenderer {
                material: *material.as_bytes(),
                sort_order: 9,
                sort_layer: 2,
                casts_shadows: 0,
                global_illumination: 1,
                lightmap_scale: 2.5,
            };

            enter_deferred();
            begin_script_overlay();

            let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
            assert_eq!(status, StatusCode::Ok);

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
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out, mr);
            scope.with_mut(|world| assert!(world.get_component::<MeshRenderer3D>(e).is_none()));

            end_script_overlay();
            exit_deferred();
            scope.with_mut(crate::domain_commands::flush_domain_commands);

            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer3D>(e).unwrap();
                assert_eq!(*live.material.0.uuid().as_bytes(), *material.as_bytes());
                assert_eq!(live.sort_order, 9);
                assert_eq!(
                    live.global_illumination,
                    acacia_render3d::GlobalIllumination::Lightmap
                );
                assert_eq!(live.lightmap_scale, 2.5);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_no_component() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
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
            assert_eq!(status, StatusCode::ComponentNotFound);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_set_rejects_invalid_bool_bytes() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let invalid_shadows = FfiMeshRenderer {
                material: *uuid::Uuid::new_v4().as_bytes(),
                sort_order: 0,
                sort_layer: 0,
                casts_shadows: 2,
                global_illumination: 1,
                lightmap_scale: 2.5,
            };

            assert_eq!(
                unsafe {
                    acacia_mesh_renderer_set(entity, &invalid_shadows as *const FfiMeshRenderer)
                },
                StatusCode::InvalidArgument
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_filter_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let uuid = uuid::Uuid::new_v4();
            let filter = FfiMeshFilter {
                mesh: *uuid.as_bytes(),
            };

            let status = unsafe { acacia_mesh_filter_set(entity, &filter as *const FfiMeshFilter) };
            assert_eq!(status, StatusCode::Ok);

            let mut out = FfiMeshFilter { mesh: [0u8; 16] };
            let status = unsafe { acacia_mesh_filter_get(entity, &mut out as *mut FfiMeshFilter) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out.mesh, *uuid.as_bytes());
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_decal_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let e = acacia_core::Entity::from(entity);
            let material = uuid::Uuid::new_v4();
            let decal = FfiDecal {
                material: *material.as_bytes(),
                priority: 12,
                layer_mask: 7,
                channels: DecalChannels::ALBEDO.bits(),
            };

            enter_deferred();
            begin_script_overlay();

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
            assert_eq!(out, decal);
            scope.with_mut(|world| assert!(world.get_component::<Decal>(e).is_none()));

            end_script_overlay();
            exit_deferred();
            scope.with_mut(crate::domain_commands::flush_domain_commands);

            scope.with_mut(|world| {
                let live = world.get_component::<Decal>(e).unwrap();
                assert_eq!(*live.material.uuid().as_bytes(), *material.as_bytes());
                assert_eq!(live.priority, 12);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_skin_data_round_trip() {
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let matrices = [
                1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 3.0, 4.0, 1.0,
                0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0, 1.0,
            ];
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_matrices(entity, matrices.as_ptr(), 2)
            };
            assert_eq!(status, StatusCode::Ok);

            let influences = [
                FfiSkinInfluence {
                    joint0: 0,
                    joint1: 1,
                    joint2: 2,
                    joint3: 3,
                    weight0: 0.4,
                    weight1: 0.3,
                    weight2: 0.2,
                    weight3: 0.1,
                },
                FfiSkinInfluence {
                    joint0: 4,
                    joint1: 5,
                    joint2: 6,
                    joint3: 7,
                    weight0: 1.0,
                    weight1: 0.0,
                    weight2: 0.0,
                    weight3: 0.0,
                },
            ];
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(entity, influences.as_ptr(), 2)
            };
            assert_eq!(status, StatusCode::Ok);

            let mut matrix_count = 0u32;
            let status = unsafe {
                acacia_skinned_mesh_renderer_get_skin_matrix_count(
                    entity,
                    &mut matrix_count as *mut u32,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(matrix_count, 2);

            let mut influence_count = 0u32;
            let status = unsafe {
                acacia_skinned_mesh_renderer_get_skin_influence_count(
                    entity,
                    &mut influence_count as *mut u32,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(influence_count, 2);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_rejects_invalid_gi_before_mutation() {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            for (global_illumination, lightmap_scale) in [
                (2, 1.0),
                (0, 0.0),
                (1, -1.0),
                (1, f32::NAN),
                (1, f32::INFINITY),
            ] {
                let value = FfiMeshRenderer {
                    material: [0; 16],
                    sort_order: 0,
                    sort_layer: 0,
                    casts_shadows: 1,
                    global_illumination,
                    lightmap_scale,
                };
                assert_eq!(
                    unsafe { acacia_mesh_renderer_set(entity, &value) },
                    StatusCode::InvalidArgument
                );
            }
            scope.with_mut(|world| {
                assert!(
                    world
                        .get_component::<MeshRenderer3D>(entity.into())
                        .is_none()
                )
            });
        })
        .expect("no world is bound");
    }
