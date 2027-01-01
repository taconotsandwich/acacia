use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts};
use acacia_core::{AssetId, Matrix4x4, Vector3};
use acacia_ecs::World;
use acacia_ffi_abi::{In, Out};
use acacia_render3d::engine::MAX_INSTANCED_MESH_INSTANCES;
use acacia_render3d::{InstanceSpace, InstancedMeshRenderer, MaterialId, MeshData, RuntimeMeshRegistry};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{self, DeferredCommandScope};
use acacia_scripting_core::{FfiBool, StatusCode};
use acacia_scripting_ffi::ffi::component_probe::{
    acacia_component_exists, acacia_component_get_enabled, acacia_component_set_enabled,
};

use crate::ffi_types::{FfiInstanceSpace, FfiInstancedMeshRenderer, FfiMeshRef, FfiShadowCastingMode};
use crate::instanced_mesh::{
    acacia_instanced_mesh_renderer_clear, acacia_instanced_mesh_renderer_get,
    acacia_instanced_mesh_renderer_get_instance_count, acacia_instanced_mesh_renderer_get_transform,
    acacia_instanced_mesh_renderer_get_visible_count, acacia_instanced_mesh_renderer_last_error,
    acacia_instanced_mesh_renderer_set, acacia_instanced_mesh_renderer_set_transform,
    acacia_instanced_mesh_renderer_set_transforms, acacia_instanced_mesh_renderer_set_transforms_range,
    acacia_instanced_mesh_renderer_set_visible_count,
};

fn blank_ffi() -> FfiInstancedMeshRenderer {
    FfiInstancedMeshRenderer {
        mesh: FfiMeshRef {
            kind: 0,
            _pad: [0; 7],
            handle: 0,
            asset_id: [0; 16],
        },
        material: [0; 16],
        sort_order: 0,
        sort_layer: 0,
        shadow_casting_mode: FfiShadowCastingMode::ON,
        receive_shadows: 1,
        space: FfiInstanceSpace::LOCAL,
    }
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<InstancedMeshRenderer>("InstancedMeshRenderer");
    world.insert_resource(RuntimeMeshRegistry::new());
    world
}

#[test]
fn immediate_header_and_transforms_round_trip_and_validate() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, InstancedMeshRenderer::default());
    let missing_entity = world.spawn();
    let dead_entity = world.spawn();
    world.despawn(dead_entity);

    let runtime_handle = world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: &[Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y],
            indices: &[0, 1, 2],
            ..Default::default()
        })
        .unwrap();
    let mat_id = AssetId::new();

    enter_world(&mut world, |scope| {
        let mut out = blank_ffi();
        assert_eq!(
            acacia_instanced_mesh_renderer_get(missing_entity.into(), Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_instanced_mesh_renderer_get(dead_entity.into(), Out::from(&mut out)),
            StatusCode::EntityDead
        );

        // Unset -> unset material allows setting Space without failing EmptyMaterial.
        let mut first_set = blank_ffi();
        first_set.space = FfiInstanceSpace::WORLD;
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&first_set)),
            StatusCode::Ok
        );
        // Does not silently add on missing entity.
        assert_eq!(
            acacia_instanced_mesh_renderer_set(missing_entity.into(), In::from(&first_set)),
            StatusCode::ComponentNotFound
        );

        // Set RuntimeMesh + material + sort + shadow + space.
        let full = FfiInstancedMeshRenderer {
            mesh: FfiMeshRef::from(mesh_ref_from_parts(MeshRefParts::Runtime(runtime_handle.value()))),
            material: *mat_id.value().as_bytes(),
            sort_order: -15,
            sort_layer: 4,
            shadow_casting_mode: FfiShadowCastingMode::TWO_SIDED,
            receive_shadows: 0,
            space: FfiInstanceSpace::WORLD,
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&full)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_instanced_mesh_renderer_get(entity.into(), Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, full);

        // Attempting to clear a set material back to nil fails with EmptyMaterial (5).
        let cleared_mat = FfiInstancedMeshRenderer {
            material: [0; 16],
            ..full
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&cleared_mat)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 5);

        // Invalid enum / bool / wire mesh bytes fail with InvalidArgument and leave last_error = 255.
        let bad_space = FfiInstancedMeshRenderer {
            space: FfiInstanceSpace(9),
            ..full
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&bad_space)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 255);

        let bad_mode = FfiInstancedMeshRenderer {
            shadow_casting_mode: FfiShadowCastingMode(4),
            ..full
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&bad_mode)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 255);

        let bad_bool = FfiInstancedMeshRenderer {
            receive_shadows: 2,
            ..full
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&bad_bool)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 255);

        let bad_mesh = FfiInstancedMeshRenderer {
            mesh: FfiMeshRef {
                kind: 2,
                _pad: [0; 7],
                handle: 0,
                asset_id: [0; 16],
            },
            ..full
        };
        assert_eq!(
            acacia_instanced_mesh_renderer_set(entity.into(), In::from(&bad_mesh)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 255);

        // Transforms set/range/single/get/visible/clear.
        let m0 = Matrix4x4::create_scale(Vector3::new(1.0, 2.0, 3.0))
            * Matrix4x4::create_rotation_y(0.7)
            * Matrix4x4::create_translation(Vector3::new(4.0, 5.0, 6.0));
        let m1 = Matrix4x4::create_translation(Vector3::new(-2.0, 8.0, 1.0));
        let m2 = Matrix4x4::create_translation(Vector3::new(9.0, 0.0, -3.0));
        let mut raw = Vec::new();
        for m in [m0, m1, m2] {
            raw.extend_from_slice(&m.to_array());
        }
        assert_eq!(
            // SAFETY: `raw` holds `3 * 16` contiguous finite floats.
            unsafe { acacia_instanced_mesh_renderer_set_transforms(entity.into(), raw.as_ptr(), 3) },
            StatusCode::Ok
        );
        let mut count = 0u32;
        let mut visible = 0u32;
        assert_eq!(
            acacia_instanced_mesh_renderer_get_instance_count(entity.into(), Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_instanced_mesh_renderer_get_visible_count(entity.into(), Out::from(&mut visible)),
            StatusCode::Ok
        );
        assert_eq!((count, visible), (3, 3));

        let mut read_back = [0.0f32; 16];
        assert_eq!(
            // SAFETY: `read_back` has 16 writable float slots.
            unsafe { acacia_instanced_mesh_renderer_get_transform(entity.into(), 0, read_back.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(Matrix4x4::from_array(read_back), m0);

        // Out-of-bounds read -> IndexOutOfBounds (1).
        assert_eq!(
            // SAFETY: `read_back` has 16 writable float slots.
            unsafe { acacia_instanced_mesh_renderer_get_transform(entity.into(), 3, read_back.as_mut_ptr()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 1);

        // Range out of bounds -> RangeOutOfBounds (2).
        assert_eq!(
            // SAFETY: `raw` holds `3 * 16 >= 2 * 16` contiguous readable floats.
            unsafe { acacia_instanced_mesh_renderer_set_transforms_range(entity.into(), 2, raw.as_ptr(), 2) },
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 2);

        // VisibleCount > InstanceCount -> VisibleCountExceedsInstanceCount (3).
        assert_eq!(
            acacia_instanced_mesh_renderer_set_visible_count(entity.into(), 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 3);

        // Limit exceeded -> InstanceLimitExceeded (4), rejected without dereferencing pointer.
        assert_eq!(
            // SAFETY: `count` exceeds MAX_INSTANCED_MESH_INSTANCES, rejected before reading pointer.
            unsafe {
                acacia_instanced_mesh_renderer_set_transforms(
                    entity.into(),
                    std::ptr::null(),
                    (MAX_INSTANCED_MESH_INSTANCES + 1) as u32,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 4);

        // NaN matrix -> NonFiniteTransform (0), leaves state unchanged.
        let nan_raw = Matrix4x4::create_translation(Vector3::new(f32::NAN, 0.0, 0.0)).to_array();
        assert_eq!(
            // SAFETY: `nan_raw` holds 16 readable floats.
            unsafe { acacia_instanced_mesh_renderer_set_transform(entity.into(), 1, nan_raw.as_ptr()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_instanced_mesh_renderer_last_error(), 0);

        // Valid single + range + visible + clear.
        let m1_new = Matrix4x4::create_translation(Vector3::new(10.0, 20.0, 30.0));
        let m1_raw = m1_new.to_array();
        assert_eq!(
            // SAFETY: `m1_raw` holds 16 readable floats.
            unsafe { acacia_instanced_mesh_renderer_set_transform(entity.into(), 1, m1_raw.as_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `read_back` has 16 writable float slots.
            unsafe { acacia_instanced_mesh_renderer_get_transform(entity.into(), 1, read_back.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(Matrix4x4::from_array(read_back), m1_new);

        assert_eq!(
            acacia_instanced_mesh_renderer_set_visible_count(entity.into(), 2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_instanced_mesh_renderer_get_visible_count(entity.into(), Out::from(&mut visible)),
            StatusCode::Ok
        );
        assert_eq!(visible, 2);

        assert_eq!(acacia_instanced_mesh_renderer_clear(entity.into()), StatusCode::Ok);
        assert_eq!(
            acacia_instanced_mesh_renderer_get_instance_count(entity.into(), Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 0);
        scope.with_mut(|world| {
            let comp = world.get_component::<InstancedMeshRenderer>(entity).unwrap();
            assert_eq!(comp.sort_layer(), SortLayer::new(4));
            assert_eq!(comp.sort_order(), SortOrder::new(-15));
            assert_eq!(comp.space(), InstanceSpace::World);
            assert_eq!(comp.instance_count(), 0);
        });
    })
    .expect("world bound");
}

#[test]
#[expect(clippy::disallowed_methods, reason = "the test checks the enable bit the FFI sets")]
fn deferred_overlay_and_enablement_kind_97_flush_cleanly() {
    crate::register();
    let mut world = setup_world();
    let entity = world.spawn();
    let mat_id = AssetId::new();
    let mut initial = InstancedMeshRenderer::default()
        .with_material(MaterialId(mat_id))
        .unwrap();
    let m0 = Matrix4x4::create_translation(Vector3::new(1.0, 0.0, 0.0));
    let m1 = Matrix4x4::create_translation(Vector3::new(2.0, 0.0, 0.0));
    initial.set_transforms(&[m0, m1]).unwrap();
    world.add_component(entity, initial);

    enter_world(&mut world, |scope| {
        let commands = scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world));
        script_commands::begin_script_overlay();

        // Single-slot edit reads back through overlay without mutating live world yet.
        let m1_updated = Matrix4x4::create_translation(Vector3::new(42.0, 0.0, 0.0));
        let m1_raw = m1_updated.to_array();
        assert_eq!(
            // SAFETY: `m1_raw` holds 16 readable floats.
            unsafe { acacia_instanced_mesh_renderer_set_transform(entity.into(), 1, m1_raw.as_ptr()) },
            StatusCode::Ok
        );
        let mut read_back = [0.0f32; 16];
        assert_eq!(
            // SAFETY: `read_back` has 16 writable float slots.
            unsafe { acacia_instanced_mesh_renderer_get_transform(entity.into(), 1, read_back.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(Matrix4x4::from_array(read_back), m1_updated);
        assert_eq!(
            // SAFETY: `read_back` has 16 writable float slots.
            unsafe { acacia_instanced_mesh_renderer_get_transform(entity.into(), 0, read_back.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(Matrix4x4::from_array(read_back), m0);

        // Visible count updates through overlay; invalid visible count rejected against overlay count.
        assert_eq!(
            acacia_instanced_mesh_renderer_set_visible_count(entity.into(), 1),
            StatusCode::Ok
        );
        let mut visible = 0u32;
        assert_eq!(
            acacia_instanced_mesh_renderer_get_visible_count(entity.into(), Out::from(&mut visible)),
            StatusCode::Ok
        );
        assert_eq!(visible, 1);

        // Enablement via kind 97 works in deferred mode.
        assert_eq!(acacia_component_exists(entity.into(), 97), StatusCode::Ok);
        assert_eq!(
            acacia_component_set_enabled(entity.into(), 97, FfiBool::FALSE),
            StatusCode::Ok
        );
        let mut enabled = FfiBool::TRUE;
        assert_eq!(
            acacia_component_get_enabled(entity.into(), 97, Out::from(&mut enabled)),
            StatusCode::Ok
        );
        assert!(!bool::from(enabled));

        commands.commit();
        scope.with_mut(script_commands::flush_core_commands);
        script_commands::end_script_overlay();

        scope.with_mut(|world| {
            let comp = world.get_component::<InstancedMeshRenderer>(entity).unwrap();
            assert_eq!(comp.get_transform(1), Ok(m1_updated));
            assert_eq!(comp.visible_count(), 1);
            assert!(!world.is_component_enabled::<InstancedMeshRenderer>(entity));
        });
    })
    .expect("world bound");
}
