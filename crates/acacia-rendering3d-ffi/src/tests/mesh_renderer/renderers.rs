    fn blank_mesh_renderer() -> FfiMeshRenderer {
        FfiMeshRenderer {
            material: [0; 16],
            sort_order: 0,
            sort_layer: 0,
            shadow_casting_mode: FfiShadowCastingMode::OFF,
            receive_shadows: 0,
            lightmap_scale: 0.0,
            global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
        }
    }

    fn blank_decal() -> FfiDecal {
        FfiDecal {
            material: [0; 16],
            priority: 0,
            layer_mask: 0,
            channels: 0,
        }
    }

    #[test]
    fn mesh_renderer_round_trip() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();

            let uuid = uuid::Uuid::new_v4();
            let mr = FfiMeshRenderer {
                material: *uuid.as_bytes(),
                sort_order: 42,
                sort_layer: 3,
                shadow_casting_mode: FfiShadowCastingMode::TWO_SIDED,
                receive_shadows: 0,
                global_illumination: FfiGlobalIllumination::LIGHTMAP,
                lightmap_scale: 2.5,
            };

            let status = acacia_mesh_renderer_set(entity, Some(&mr));
            assert_eq!(status, StatusCode::Ok);

            let mut out = blank_mesh_renderer();
            let status = acacia_mesh_renderer_get(entity, Out::from(&mut out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out.material, *uuid.as_bytes());
            assert_eq!(out.sort_layer, 3);
            assert_eq!(out.sort_order, 42);
            assert_eq!(out.shadow_casting_mode, FfiShadowCastingMode::TWO_SIDED);
            assert_eq!(out.receive_shadows, 0);
            assert_eq!(out.global_illumination, FfiGlobalIllumination::PROBE_VOLUMES);
            assert_eq!(out.lightmap_scale, 1.0);
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_mesh_renderer_reads_pending_write_and_flushes() {
    crate::register();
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
                shadow_casting_mode: FfiShadowCastingMode::SHADOWS_ONLY,
                receive_shadows: 0,
                global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
                lightmap_scale: 1.0,
            };

            enter_deferred();
            begin_script_overlay();

            let status = acacia_mesh_renderer_set(entity, Some(&mr));
            assert_eq!(status, StatusCode::Ok);

            let mut out = blank_mesh_renderer();
            let status = acacia_mesh_renderer_get(entity, Out::from(&mut out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out, mr);
            scope.with_mut(|world| assert!(world.get_component::<MeshRenderer>(e).is_none()));

            end_script_overlay();
            exit_deferred();
            scope.with_mut(acacia_scripting_ffi::domain_commands::flush_domain_commands);

            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(e).unwrap();
                assert_eq!(*live.material().id().value().as_bytes(), *material.as_bytes());
                assert_eq!(live.sort_order(), acacia_app::SortOrder::new(9));
                assert_eq!(
                    live.global_illumination(),
                    acacia_render3d::GlobalIllumination::ProbeVolumes
                );
                assert_eq!(live.lightmap_scale(), 1.0);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_get_no_component() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let status = acacia_mesh_renderer_get(entity, Out::from(&mut blank_mesh_renderer()));
            assert_eq!(status, StatusCode::ComponentNotFound);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_set_rejects_invalid_shadow_fields() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let invalid_mode = FfiMeshRenderer {
                material: *uuid::Uuid::new_v4().as_bytes(),
                sort_order: 0,
                sort_layer: 0,
                shadow_casting_mode: FfiShadowCastingMode(4),
                receive_shadows: 1,
                global_illumination: FfiGlobalIllumination::LIGHTMAP,
                lightmap_scale: 2.5,
            };
            assert_eq!(
                acacia_mesh_renderer_set(entity, Some(&invalid_mode)),
                StatusCode::InvalidArgument
            );

            let invalid_receive = FfiMeshRenderer {
                material: *uuid::Uuid::new_v4().as_bytes(),
                sort_order: 0,
                sort_layer: 0,
                shadow_casting_mode: FfiShadowCastingMode::ON,
                receive_shadows: 2,
                global_illumination: FfiGlobalIllumination::LIGHTMAP,
                lightmap_scale: 2.5,
            };
            assert_eq!(
                acacia_mesh_renderer_set(entity, Some(&invalid_receive)),
                StatusCode::InvalidArgument
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_filter_round_trip() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |_| {
            let entity = acacia_entity_create();
            let uuid = uuid::Uuid::new_v4();
            let asset_ref =
                acacia_render3d::MeshRef::from(acacia_core::AssetRef::<acacia_mesh::Mesh>::from_uuid(uuid));
            let filter = FfiMeshFilter {
                mesh: FfiMeshRef::from(asset_ref),
            };

            let status = acacia_mesh_filter_set(entity, Some(&filter));
            assert_eq!(status, StatusCode::Ok);

            let mut out = FfiMeshFilter {
                mesh: FfiMeshRef::from(acacia_render3d::MeshRef::nil()),
            };
            let status = acacia_mesh_filter_get(entity, Out::from(&mut out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out, filter);

            // Runtime mesh reference round-trips its handle without losing kind.
            let runtime_ref = acacia_render3d::engine::mesh_ref_from_parts(
                acacia_render3d::engine::MeshRefParts::Runtime(0x0000_0001_0000_0007),
            );
            let runtime_filter = FfiMeshFilter {
                mesh: FfiMeshRef::from(runtime_ref),
            };
            assert_eq!(acacia_mesh_filter_set(entity, Some(&runtime_filter)), StatusCode::Ok);
            assert_eq!(acacia_mesh_filter_get(entity, Out::from(&mut out)), StatusCode::Ok);
            assert_eq!(out, runtime_filter);

            // Clearing back to nil succeeds and reads back empty.
            let nil_filter = FfiMeshFilter {
                mesh: FfiMeshRef::from(acacia_render3d::MeshRef::nil()),
            };
            assert_eq!(acacia_mesh_filter_set(entity, Some(&nil_filter)), StatusCode::Ok);
            assert_eq!(acacia_mesh_filter_get(entity, Out::from(&mut out)), StatusCode::Ok);
            assert_eq!(out, nil_filter);
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_filter_set_rejects_malformed_mesh_ref_before_mutation() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let malformed_cases = [
                FfiMeshRef { kind: 9, _pad: [0; 7], handle: 0, asset_id: [0; 16] },
                FfiMeshRef { kind: 0, _pad: [0; 7], handle: 1, asset_id: [0; 16] },
                FfiMeshRef { kind: 1, _pad: [0; 7], handle: 0, asset_id: [0; 16] },
                FfiMeshRef { kind: 1, _pad: [0; 7], handle: 1, asset_id: [1; 16] },
                FfiMeshRef { kind: 2, _pad: [0; 7], handle: 0, asset_id: [0; 16] },
                FfiMeshRef { kind: 2, _pad: [0; 7], handle: 0x0000_0001_0000_0000, asset_id: [1; 16] },
            ];
            for bad in malformed_cases {
                let filter = FfiMeshFilter { mesh: bad };
                assert_eq!(
                    acacia_mesh_filter_set(entity, Some(&filter)),
                    StatusCode::InvalidArgument,
                    "expected rejection for {bad:?}"
                );
            }
            scope.with_mut(|world| {
                assert!(world.get_component::<MeshFilter>(entity.into()).is_none());
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn deferred_decal_reads_pending_write_and_flushes() {
    crate::register();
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

            let status = acacia_decal_set(entity, Some(&decal));
            assert_eq!(status, StatusCode::Ok);

            let mut out = blank_decal();
            let status = acacia_decal_get(entity, Out::from(&mut out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(out, decal);
            scope.with_mut(|world| assert!(world.get_component::<Decal>(e).is_none()));

            end_script_overlay();
            exit_deferred();
            scope.with_mut(acacia_scripting_ffi::domain_commands::flush_domain_commands);

            scope.with_mut(|world| {
                let live = world.get_component::<Decal>(e).unwrap();
                assert_eq!(*live.material().id().value().as_bytes(), *material.as_bytes());
                assert_eq!(live.priority(), 12);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_skin_data_round_trip() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let matrices = [
                1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 3.0, 4.0, 1.0,
                0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0, 1.0,
            ];
            // SAFETY: `matrices` holds two column-major 4x4 matrices.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_matrices(entity, matrices.as_ptr(), 2)
            };
            assert_eq!(status, StatusCode::Ok);

            let counts = [6_u8, 1];
            let influences: Vec<FfiSkinInfluence> = (0..6)
                .map(|joint| FfiSkinInfluence { joint, weight: 1.0 })
                .chain([FfiSkinInfluence { joint: 7, weight: 0.5 }])
                .collect();
            // SAFETY: `counts` holds two counts and `influences` seven influences.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(
                    entity,
                    counts.as_ptr(),
                    2,
                    influences.as_ptr(),
                    7,
                )
            };
            assert_eq!(status, StatusCode::Ok);
            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                let renderer = world.get_component::<SkinnedMeshRenderer>(e).expect("renderer");
                let skin = renderer.skin_influences();
                assert_eq!(skin.vertex_count(), 2);
                assert_eq!(skin.max_per_vertex(), 6);
                assert_eq!(
                    skin.vertex(1),
                    Some(&[acacia_core::SkinInfluence::new(7, 1.0)][..])
                );
            });

            let mut matrix_count = 0_u32;
            let status = acacia_skinned_mesh_renderer_get_skin_matrix_count(
                entity,
                Out::from(&mut matrix_count),
            );
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(matrix_count, 2);

            let (status, influence_count) =
                out_value(|out| acacia_skinned_mesh_renderer_get_skin_influence_count(entity, out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(influence_count, 7);

            assert_eq!(acacia_skinned_mesh_renderer_clear_skinning(entity), StatusCode::Ok);
            let mut cleared_matrices = 99_u32;
            assert_eq!(
                acacia_skinned_mesh_renderer_get_skin_matrix_count(entity, Out::from(&mut cleared_matrices)),
                StatusCode::Ok
            );
            assert_eq!(cleared_matrices, 0);
            let (status, cleared_influences) =
                out_value(|out| acacia_skinned_mesh_renderer_get_skin_influence_count(entity, out));
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(cleared_influences, 0);

            let bare = acacia_entity_create();
            assert_eq!(
                acacia_skinned_mesh_renderer_clear_skinning(bare),
                StatusCode::ComponentNotFound
            );
            acacia_scripting_core::ffi::entity::acacia_entity_destroy(bare);
            assert_eq!(
                acacia_skinned_mesh_renderer_clear_skinning(bare),
                StatusCode::EntityDead
            );
        })
        .expect("no world is bound");
    }

    #[test]
    fn skinned_mesh_renderer_refuses_influences_before_mutation() {
    crate::register();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let counts = [2_u8];
            let mismatched = [FfiSkinInfluence { joint: 0, weight: 1.0 }];
            // SAFETY: `counts` holds one count and `mismatched` one influence.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(entity, counts.as_ptr(), 1, mismatched.as_ptr(), 1)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(
                peek_last_error(),
                "influences: the vertex counts sum to 2 influences but the list holds 1"
            );

            let negative = [
                FfiSkinInfluence { joint: 0, weight: 1.0 },
                FfiSkinInfluence { joint: 1, weight: -1.0 },
            ];
            // SAFETY: `counts` holds one count and `negative` two influences.
            let status = unsafe {
                acacia_skinned_mesh_renderer_set_skin_influences(entity, counts.as_ptr(), 1, negative.as_ptr(), 2)
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "influences: influence 1 of vertex 0 has a negative weight");

            let e = acacia_core::Entity::from(entity);
            scope.with_mut(|world| {
                assert!(world.get_component::<SkinnedMeshRenderer>(e).is_none());
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_set_preserves_authored_bake_layout_immediate_and_deferred() {
        crate::register();
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        let entity = world.spawn();
        let initial_material = uuid::Uuid::new_v4();
        let mut authored = MeshRenderer::default().with_material(acacia_render3d::MaterialId(
            acacia_core::AssetId::from_uuid(initial_material),
        ).into());
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut authored,
            acacia_render3d::GlobalIllumination::Lightmap,
        );
        acacia_render3d::engine::set_mesh_renderer_lightmap_scale(&mut authored, 2.5);
        world.add_component(entity, authored);

        enter_world(&mut world, |scope| {
            let next_material = uuid::Uuid::new_v4();
            let attempt = FfiMeshRenderer {
                material: *next_material.as_bytes(),
                sort_order: 7,
                sort_layer: 2,
                shadow_casting_mode: FfiShadowCastingMode::OFF,
                receive_shadows: 0,
                global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
                lightmap_scale: 4.0,
            };
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&attempt)), StatusCode::Ok);

            let mut out = blank_mesh_renderer();
            assert_eq!(
                acacia_mesh_renderer_get(entity.into(), Out::from(&mut out)),
                StatusCode::Ok
            );
            assert_eq!(out.material, *next_material.as_bytes());
            assert_eq!(out.sort_order, 7);
            assert_eq!(out.sort_layer, 2);
            assert_eq!(out.shadow_casting_mode, FfiShadowCastingMode::OFF);
            assert_eq!(out.receive_shadows, 0);
            assert_eq!(out.global_illumination, FfiGlobalIllumination::LIGHTMAP);
            assert_eq!(out.lightmap_scale, 2.5);

            enter_deferred();
            begin_script_overlay();
            let deferred_attempt = FfiMeshRenderer {
                sort_order: 11,
                global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
                lightmap_scale: 8.0,
                ..attempt
            };
            assert_eq!(
                acacia_mesh_renderer_set(entity.into(), Some(&deferred_attempt)),
                StatusCode::Ok
            );
            let mut overlaid = blank_mesh_renderer();
            assert_eq!(
                acacia_mesh_renderer_get(entity.into(), Out::from(&mut overlaid)),
                StatusCode::Ok
            );
            assert_eq!(overlaid.sort_order, 11);
            assert_eq!(overlaid.global_illumination, FfiGlobalIllumination::LIGHTMAP);
            assert_eq!(overlaid.lightmap_scale, 2.5);
            end_script_overlay();
            exit_deferred();
            scope.with_mut(acacia_scripting_ffi::domain_commands::flush_domain_commands);

            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert_eq!(live.sort_order(), acacia_app::SortOrder::new(11));
                assert_eq!(
                    live.global_illumination(),
                    acacia_render3d::GlobalIllumination::Lightmap
                );
                assert_eq!(live.lightmap_scale(), 2.5);
            });
        })
        .expect("no world is bound");
    }

    #[test]
    fn mesh_renderer_set_updates_each_writable_field_and_skips_unchanged() {
        crate::register();
        use acacia_core::Entity;
        use acacia_ecs::query::filter::Changed;
        use acacia_ecs::query::policy::Active;

        let mut world = setup_world();
        let entity = world.spawn();
        let mat_a = uuid::Uuid::new_v4();
        let mat_b = uuid::Uuid::new_v4();
        let mut authored = MeshRenderer::default()
            .with_material(acacia_render3d::MaterialId(acacia_core::AssetId::from_uuid(mat_a)).into())
            .with_sort_order(acacia_app::SortOrder::new(1))
            .with_sort_layer(acacia_app::SortLayer::new(2))
            .with_shadow_casting_mode(acacia_core::ShadowCastingMode::On)
            .with_receive_shadows(true);
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut authored,
            acacia_render3d::GlobalIllumination::Lightmap,
        );
        acacia_render3d::engine::set_mesh_renderer_lightmap_scale(&mut authored, 3.0);
        world.add_component(entity, authored);
        let mut reader = acacia_ecs::change_detection::ChangeReader::from_cursor(world.change_cursor());

        enter_world(&mut world, |scope| {
            let base = FfiMeshRenderer {
                material: *mat_a.as_bytes(),
                sort_order: 1,
                sort_layer: 2,
                shadow_casting_mode: FfiShadowCastingMode::ON,
                receive_shadows: 1,
                global_illumination: FfiGlobalIllumination::PROBE_VOLUMES,
                lightmap_scale: 9.0,
            };
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&base)), StatusCode::Ok);
            scope.with_mut(|world| {
                let mut changed = 0;
                world.query_each_tracked::<Entity, Active, Changed<MeshRenderer>>(&mut reader, |_| changed += 1);
                assert_eq!(changed, 0, "unchanged writable fields must not mark changed");
            });

            let mut next = base;
            next.material = *mat_b.as_bytes();
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&next)), StatusCode::Ok);
            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert_eq!(live.material().id().value(), mat_b);
            });

            next.sort_order = 5;
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&next)), StatusCode::Ok);
            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert_eq!(live.sort_order(), acacia_app::SortOrder::new(5));
            });

            next.sort_layer = 6;
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&next)), StatusCode::Ok);
            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert_eq!(live.sort_layer(), acacia_app::SortLayer::new(6));
            });

            next.shadow_casting_mode = FfiShadowCastingMode::SHADOWS_ONLY;
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&next)), StatusCode::Ok);
            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert_eq!(
                    live.shadow_casting_mode(),
                    acacia_core::ShadowCastingMode::ShadowsOnly
                );
                assert!(live.receive_shadows());
            });

            next.receive_shadows = 0;
            assert_eq!(acacia_mesh_renderer_set(entity.into(), Some(&next)), StatusCode::Ok);
            scope.with_mut(|world| {
                let live = world.get_component::<MeshRenderer>(entity).unwrap();
                assert!(!live.receive_shadows());
                assert_eq!(
                    live.global_illumination(),
                    acacia_render3d::GlobalIllumination::Lightmap
                );
                assert_eq!(live.lightmap_scale(), 3.0);
            });
        })
        .expect("no world is bound");
    }
