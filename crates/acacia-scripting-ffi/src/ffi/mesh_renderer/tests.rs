use super::*;

#[cfg(test)]
mod tests {
    #[cfg(feature = "acacia-animation")]
    use acacia_animation::{MorphTargetData, MorphTargetRef, MorphWeights};
    #[cfg(feature = "acacia-animation")]
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    #[cfg(feature = "acacia-animation")]
    use acacia_loader::Handle;
    use acacia_render::{
        BillboardRenderer, Decal, DecalChannels, MeshFilter, MeshRenderer, SkinnedMeshRenderer,
    };

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiEntity, StatusCode};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<BillboardRenderer>("BillboardRenderer3D");
        world.register_component::<Decal>("Decal3D");
        world.register_component::<MeshFilter>("MeshFilter3D");
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        #[cfg(feature = "acacia-animation")]
        world.register_component::<MorphTargetRef>("MorphTargetRef");
        #[cfg(feature = "acacia-animation")]
        world.register_component::<MorphWeights>("MorphWeights");
        world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer3D");
        world
    }

    #[test]
    fn mesh_renderer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let uuid = uuid::Uuid::new_v4();
        let mr = FfiMeshRenderer {
            material: *uuid.as_bytes(),
            sort_order: 42,
            enabled: 1,
            sort_layer: 3,
            casts_shadows: 1,
        };

        let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.enabled, 1);
        assert_eq!(out.sort_layer, 3);
        assert_eq!(out.sort_order, 42);
        assert_eq!(out.casts_shadows, 1);

        clear_world_ptr();
    }

    #[test]
    fn deferred_mesh_renderer_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let material = uuid::Uuid::new_v4();
        let mr = FfiMeshRenderer {
            material: *material.as_bytes(),
            sort_order: 9,
            enabled: 1,
            sort_layer: 2,
            casts_shadows: 0,
        };

        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, mr);
        assert!(world.get_component::<MeshRenderer>(e).is_none());

        end_script_overlay();
        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world.get_component::<MeshRenderer>(e).unwrap();
        assert_eq!(*live.material.0.uuid().as_bytes(), *material.as_bytes());
        assert_eq!(live.sort_order, 9);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_set_rejects_invalid_bool_bytes() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let invalid_enabled = FfiMeshRenderer {
            material: *uuid::Uuid::new_v4().as_bytes(),
            sort_order: 0,
            enabled: 2,
            sort_layer: 0,
            casts_shadows: 1,
        };
        let invalid_shadows = FfiMeshRenderer {
            material: *uuid::Uuid::new_v4().as_bytes(),
            sort_order: 0,
            enabled: 1,
            sort_layer: 0,
            casts_shadows: 2,
        };

        assert_eq!(
            unsafe { acacia_mesh_renderer_set(entity, &invalid_enabled as *const FfiMeshRenderer) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_mesh_renderer_set(entity, &invalid_shadows as *const FfiMeshRenderer) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn mesh_filter_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn deferred_decal_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let material = uuid::Uuid::new_v4();
        let decal = FfiDecal {
            material: *material.as_bytes(),
            enabled: 0,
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
            enabled: 0,
            priority: 0,
            layer_mask: 0,
            channels: 0,
        };
        let status = unsafe { acacia_decal_get(entity, &mut out as *mut FfiDecal) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, decal);
        assert!(world.get_component::<Decal>(e).is_none());

        end_script_overlay();
        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world.get_component::<Decal>(e).unwrap();
        assert_eq!(*live.material.uuid().as_bytes(), *material.as_bytes());
        assert!(!live.enabled);
        assert_eq!(live.priority, 12);

        clear_world_ptr();
    }

    #[test]
    fn skinned_mesh_renderer_skin_data_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let matrices = [
            1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 3.0, 4.0, 1.0, 0.5,
            0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0, 1.0,
        ];
        let status =
            unsafe { acacia_skinned_mesh_renderer_set_skin_matrices(entity, matrices.as_ptr(), 2) };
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

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-animation")]
    fn skinned_mesh_renderer_blend_shape_weight_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        world.add_component(native_entity, SkinnedMeshRenderer::default());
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
    #[cfg(feature = "acacia-animation")]
    fn skinned_mesh_renderer_rejects_invalid_blend_shape_weights() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        world.add_component(native_entity, SkinnedMeshRenderer::default());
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
    #[cfg(feature = "acacia-animation")]
    fn skinned_mesh_renderer_blend_shape_index_queries_loaded_targets() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        let morphs = MorphTargetData {
            vertex_count: 1,
            targets: vec![
                acacia_animation::MorphTarget {
                    name: "Blink".to_string(),
                    position_deltas: vec![[0.0, 0.1, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
                acacia_animation::MorphTarget {
                    name: "Smile".to_string(),
                    position_deltas: vec![[0.2, 0.0, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
            ],
        };
        let handle = Handle::<MorphTargetData>::new(morph_id);
        assert!(handle.set_loading());
        assert!(handle.set_loaded(morphs));
        world.add_component(native_entity, SkinnedMeshRenderer::default());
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
    #[cfg(feature = "acacia-animation")]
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
}
