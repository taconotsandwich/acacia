use acacia_app::{App, MinimalPlugins, SortLayer, SortOrder};
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, AssetRef, Matrix4x4, Quaternion, ShadowCastingMode, Vector3};
use acacia_ecs::{RenderLayers, World, WorldTransform3D};
use acacia_loader::Handle;
use acacia_mesh::{Mesh, cube_mesh};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use crate::components::MaterialId;
use crate::engine::{
    InstancedMeshHeader, check_set_instanced_mesh_header, check_set_instanced_mesh_transforms,
    instanced_mesh_error_code, instanced_mesh_renderer_from_handle,
};
use crate::instance_buffer::INSTANCE_FLAG_NO_RECEIVE_SHADOWS;
use crate::instance_table::{InstanceTable, sync_instance_table};
use crate::instanced_mesh::sync::{
    INSTANCED_MESH_OWNER_KEY, install_instanced_mesh_sync, sync_instanced_mesh_renderers_system,
};
use crate::instanced_mesh::{
    InstanceSpace, InstancedMeshError, InstancedMeshRenderer, MAX_INSTANCED_MESH_INSTANCES,
    register_instanced_mesh_renderer_descriptor,
};
use crate::plugin::RenderPlugin3D;
use crate::runtime_mesh::{MeshData, RuntimeMeshRegistry};
use crate::static_instances::{
    InstanceRange, StaticInstanceBatches, StaticInstanceOwner, upload_static_instance_batches_system,
};
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts};
use acacia_core::{MeshKind, MeshRef};

fn loaded_cube_handle() -> Handle<Mesh> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, cube_mesh());
    handle
}

fn setup_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");
    app.add_plugin(RenderPlugin3D);
    app
}

fn sync_and_upload(world: &mut World) {
    sync_instance_table(world);
    sync_instanced_mesh_renderers_system(world);
    upload_static_instance_batches_system(world);
}

#[test]
fn defaults_builders_and_validation_rules() {
    let mut renderer = InstancedMeshRenderer::default();
    assert!(renderer.mesh().is_nil());
    assert_eq!(renderer.material(), AssetRef::nil());
    assert_eq!(renderer.shadow_casting_mode(), ShadowCastingMode::On);
    assert!(renderer.receive_shadows());
    assert_eq!(renderer.sort_layer(), SortLayer::new(0));
    assert_eq!(renderer.sort_order(), SortOrder::new(0));
    assert_eq!(renderer.space(), InstanceSpace::Local);
    assert_eq!(renderer.instance_count(), 0);
    assert_eq!(renderer.visible_count(), 0);

    assert_eq!(
        renderer.set_material(MaterialId(AssetId::NIL).into()),
        Err(InstancedMeshError::EmptyMaterial)
    );
    assert_eq!(
        InstancedMeshRenderer::default()
            .with_material(MaterialId(AssetId::NIL).into())
            .unwrap_err(),
        InstancedMeshError::EmptyMaterial
    );

    let mesh_id = AssetId::new();
    let mat_id = MaterialId(AssetId::new());
    let mesh_ref = MeshRef::from(AssetRef::<Mesh>::new(mesh_id));
    let mut renderer = InstancedMeshRenderer::default()
        .with_mesh(mesh_ref)
        .with_material(mat_id.into())
        .unwrap()
        .with_shadow_casting_mode(ShadowCastingMode::TwoSided)
        .with_receive_shadows(false)
        .with_sort_layer(SortLayer::new(4))
        .with_sort_order(SortOrder::new(-12))
        .with_space(InstanceSpace::World);

    assert_eq!(renderer.mesh(), mesh_ref);
    assert_eq!(renderer.mesh().kind(), Some(MeshKind::Asset));
    assert_eq!(renderer.material(), mat_id.into());
    assert_eq!(renderer.shadow_casting_mode(), ShadowCastingMode::TwoSided);
    assert!(!renderer.receive_shadows());
    assert_eq!(renderer.sort_layer(), SortLayer::new(4));
    assert_eq!(renderer.sort_order(), SortOrder::new(-12));
    assert_eq!(renderer.space(), InstanceSpace::World);

    assert_eq!(
        renderer.get_transform(0),
        Err(InstancedMeshError::IndexOutOfBounds { index: 0, count: 0 })
    );
    assert_eq!(
        renderer.set_transform(0, Matrix4x4::IDENTITY),
        Err(InstancedMeshError::IndexOutOfBounds { index: 0, count: 0 })
    );
    assert_eq!(
        renderer.set_visible_count(1),
        Err(InstancedMeshError::VisibleCountExceedsInstanceCount { visible: 1, count: 0 })
    );

    let t0 = Matrix4x4::create_translation(Vector3::new(1.0, 2.0, 3.0));
    let t1 = Matrix4x4::create_translation(Vector3::new(4.0, 5.0, 6.0));
    let t2 = Matrix4x4::create_translation(Vector3::new(7.0, 8.0, 9.0));
    renderer.set_transforms(&[t0, t1, t2]).unwrap();
    assert_eq!(renderer.instance_count(), 3);
    assert_eq!(renderer.visible_count(), 3);
    assert_eq!(renderer.get_transform(0), Ok(t0));
    assert_eq!(renderer.get_transform(2), Ok(t2));
    assert_eq!(
        renderer.get_transform(3),
        Err(InstancedMeshError::IndexOutOfBounds { index: 3, count: 3 })
    );

    let nan_mat = Matrix4x4::create_translation(Vector3::new(f32::NAN, 0.0, 0.0));
    let inf_mat = Matrix4x4::create_translation(Vector3::new(0.0, f32::INFINITY, 0.0));
    assert_eq!(
        renderer.set_transforms(&[t0, nan_mat]),
        Err(InstancedMeshError::NonFiniteTransform { index: 1 })
    );
    assert_eq!(
        renderer.instance_count(),
        3,
        "failed set_transforms leaves state untouched"
    );
    assert_eq!(
        renderer.set_transform(1, inf_mat),
        Err(InstancedMeshError::NonFiniteTransform { index: 1 })
    );
    assert_eq!(renderer.get_transform(1), Ok(t1));

    assert_eq!(
        renderer.set_transforms_range(2, &[t0, t1]),
        Err(InstancedMeshError::RangeOutOfBounds {
            start: 2,
            len: 2,
            count: 3
        })
    );
    assert_eq!(
        renderer.set_transforms_range(4, &[]),
        Err(InstancedMeshError::RangeOutOfBounds {
            start: 4,
            len: 0,
            count: 3
        })
    );
    assert_eq!(
        renderer.set_transforms_range(1, &[t2, nan_mat]),
        Err(InstancedMeshError::NonFiniteTransform { index: 2 })
    );
    assert_eq!(
        renderer.get_transform(1),
        Ok(t1),
        "failed range update mutates no earlier element"
    );

    let updated = Matrix4x4::create_translation(Vector3::new(-3.0, 0.0, 5.0));
    renderer.set_transforms_range(1, &[updated]).unwrap();
    assert_eq!(renderer.get_transform(1), Ok(updated));
    assert_eq!(renderer.visible_count(), 3);

    renderer.set_visible_count(2).unwrap();
    assert_eq!(renderer.visible_count(), 2);
    assert_eq!(
        renderer.set_visible_count(4),
        Err(InstancedMeshError::VisibleCountExceedsInstanceCount { visible: 4, count: 3 })
    );

    renderer.clear();
    assert_eq!(renderer.instance_count(), 0);
    assert_eq!(renderer.visible_count(), 0);
}

#[test]
fn instance_limit_and_error_codes_are_enforced() {
    let too_many = vec![Matrix4x4::IDENTITY; MAX_INSTANCED_MESH_INSTANCES + 1];
    assert_eq!(
        check_set_instanced_mesh_transforms(&too_many),
        Err(InstancedMeshError::InstanceLimitExceeded {
            count: MAX_INSTANCED_MESH_INSTANCES + 1,
            limit: MAX_INSTANCED_MESH_INSTANCES,
        })
    );
    assert_eq!(
        instanced_mesh_error_code(InstancedMeshError::NonFiniteTransform { index: 0 }),
        0
    );
    assert_eq!(
        instanced_mesh_error_code(InstancedMeshError::IndexOutOfBounds { index: 0, count: 0 }),
        1
    );
    assert_eq!(
        instanced_mesh_error_code(InstancedMeshError::RangeOutOfBounds {
            start: 0,
            len: 1,
            count: 0
        }),
        2
    );
    assert_eq!(
        instanced_mesh_error_code(InstancedMeshError::VisibleCountExceedsInstanceCount { visible: 1, count: 0 }),
        3
    );
    assert_eq!(
        instanced_mesh_error_code(InstancedMeshError::InstanceLimitExceeded { count: 2, limit: 1 }),
        4
    );
    assert_eq!(instanced_mesh_error_code(InstancedMeshError::EmptyMaterial), 5);
}

#[test]
fn header_check_rejects_clearing_a_set_material_but_allows_unset_to_unset() {
    let unset = InstancedMeshHeader::from_renderer(&InstancedMeshRenderer::default());
    let mut next_unset = unset;
    next_unset.space = InstanceSpace::World;
    assert_eq!(check_set_instanced_mesh_header(unset, next_unset), Ok(next_unset));

    let set = InstancedMeshHeader {
        material: MaterialId(AssetId::new()),
        ..unset
    };
    assert_eq!(
        check_set_instanced_mesh_header(set, next_unset),
        Err(InstancedMeshError::EmptyMaterial)
    );
}

#[test]
fn node_descriptor_serializes_authored_fields_and_skips_runtime_state() {
    let mut world = World::new();
    world.register_component::<InstancedMeshRenderer>("InstancedMeshRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_instanced_mesh_renderer_descriptor(&mut registry);

    let descriptor = InstancedMeshRenderer::component_descriptor();
    assert_eq!(descriptor.key.as_str(), "acacia.render3d.InstancedMeshRenderer");
    let field_names: Vec<&str> = descriptor.fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(
        field_names,
        [
            "Mesh",
            "Material",
            "ShadowCastingMode",
            "ReceiveShadows",
            "SortLayer",
            "SortOrder",
            "Space"
        ]
    );

    let mat = MaterialId(AssetId::new());
    let mesh_id = AssetId::new();
    let entity = world.spawn();
    let mut renderer = InstancedMeshRenderer::default()
        .with_mesh(MeshRef::from(AssetRef::<Mesh>::new(mesh_id)))
        .with_material(mat.into())
        .unwrap()
        .with_shadow_casting_mode(ShadowCastingMode::ShadowsOnly)
        .with_receive_shadows(false)
        .with_sort_layer(SortLayer::new(2))
        .with_sort_order(SortOrder::new(-5))
        .with_space(InstanceSpace::World);
    renderer
        .set_transforms(&[Matrix4x4::create_translation(Vector3::new(1.0, 2.0, 3.0))])
        .unwrap();
    world.add_component(entity, renderer);

    let entry = registry.get_by_name("InstancedMeshRenderer").expect("registered");
    let encoded = (entry.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();

    let copy = world.spawn();
    (entry.deserialize_fn)(&mut world, copy, &encoded).unwrap();
    let decoded = world.get_component::<InstancedMeshRenderer>(copy).unwrap();
    assert_eq!(decoded.mesh(), MeshRef::from(AssetRef::<Mesh>::new(mesh_id)));
    assert_eq!(decoded.material(), mat.into());
    assert_eq!(decoded.shadow_casting_mode(), ShadowCastingMode::ShadowsOnly);
    assert!(!decoded.receive_shadows());
    assert_eq!(decoded.sort_layer(), SortLayer::new(2));
    assert_eq!(decoded.sort_order(), SortOrder::new(-5));
    assert_eq!(decoded.space(), InstanceSpace::World);
    assert_eq!(decoded.instance_count(), 0, "transforms are runtime-only");
    assert_eq!(decoded.visible_count(), 0);
    drop(decoded);

    let legacy_copy = world.spawn();
    let mut legacy = acacia_binary::Table::new();
    legacy.insert("CastsShadows".into(), acacia_binary::Value::Boolean(false));
    let err = (entry.deserialize_fn)(&mut world, legacy_copy, &acacia_binary::Value::Table(legacy))
        .expect_err("legacy CastsShadows on InstancedMeshRenderer must be rejected");
    assert!(err.to_string().contains("CastsShadows"));
    assert!(world.get_component::<InstancedMeshRenderer>(legacy_copy).is_none());
}

#[test]
fn sync_uploads_local_and_world_space_handles_motion_and_pooling() {
    let mut app = setup_app();
    let mesh = loaded_cube_handle();
    let material = MaterialId(AssetId::new());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(10.0, 0.0, 0.0).to_glam(),
            Quaternion::IDENTITY.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );
    app.world.add_component(entity, RenderLayers(0b101));

    let mut renderer = instanced_mesh_renderer_from_handle(mesh.clone())
        .with_material(material.into())
        .unwrap()
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(7));
    renderer
        .set_transforms(&[
            Matrix4x4::create_translation(Vector3::new(1.0, 0.0, 0.0)),
            Matrix4x4::create_translation(Vector3::new(5.0, 0.0, 0.0)),
            Matrix4x4::create_translation(Vector3::new(9.0, 0.0, 0.0)),
        ])
        .unwrap();
    app.world.add_component(entity, renderer);

    sync_and_upload(&mut app.world);

    let owner = StaticInstanceOwner {
        entity,
        key: INSTANCED_MESH_OWNER_KEY,
    };
    let initial_range = {
        let batches = app.world.resource::<StaticInstanceBatches>();
        let draws: Vec<_> = batches.draws().collect();
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].owner, owner);
        assert_eq!(draws[0].instances(), InstanceRange { first: 0, count: 3 });
        assert_eq!(draws[0].batch.sort_layer, SortLayer::new(3));
        assert_eq!(draws[0].batch.sort_order, SortOrder::new(7));
        assert!(!draws[0].batch.moving, "first upload starts settled");
        let table = app.world.resource::<InstanceTable>();
        assert_eq!(table.record(0).model_matrix[3][0], 11.0);
        assert_eq!(table.record(1).model_matrix[3][0], 15.0);
        assert_eq!(table.record(2).model_matrix[3][0], 19.0);
        assert_eq!(table.record(0).previous_model_matrix, table.record(0).model_matrix);
        assert_eq!(table.record(0).layer_mask, 0b101);
        assert!(table.record(0).bounds_radius > 0.0);
        draws[0].instances()
    };

    // Unchanged frame marks nothing dirty and performs zero uploads.
    app.world.resource_mut::<InstanceTable>().mark_uploaded();
    sync_and_upload(&mut app.world);
    assert!(
        app.world.resource_mut::<InstanceTable>().take_dirty_runs().is_empty(),
        "unchanged frame must upload zero records"
    );

    // Shrinking visible_count keeps the exact same InstanceTable range and uploads zero records.
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_visible_count(1)
        .unwrap();
    sync_and_upload(&mut app.world);
    {
        let batches = app.world.resource::<StaticInstanceBatches>();
        let draw = batches.draws().next().unwrap();
        assert_eq!(draw.instances().first, initial_range.first);
        assert_eq!(draw.instances().count, 1);
        drop(batches);
        assert!(
            app.world.resource_mut::<InstanceTable>().take_dirty_runs().is_empty(),
            "shrinking visible_count without changing transforms writes zero dirty bytes"
        );
    }

    // Pooling down to 0 and back up to 2 still keeps the same InstanceTable range.
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_visible_count(0)
        .unwrap();
    sync_and_upload(&mut app.world);
    assert_eq!(app.world.resource::<StaticInstanceBatches>().draws().count(), 0);

    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_visible_count(2)
        .unwrap();
    sync_and_upload(&mut app.world);
    {
        let batches = app.world.resource::<StaticInstanceBatches>();
        let draw = batches.draws().next().unwrap();
        assert_eq!(draw.instances(), InstanceRange { first: 0, count: 2 });
    }

    // Moving one transform preserves previous_model_matrix for one frame, then settles.
    app.world.resource_mut::<InstanceTable>().mark_uploaded();
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_transform(1, Matrix4x4::create_translation(Vector3::new(20.0, 0.0, 0.0)))
        .unwrap();
    sync_and_upload(&mut app.world);
    {
        let batches = app.world.resource::<StaticInstanceBatches>();
        assert!(batches.draws().next().unwrap().batch.moving);
        drop(batches);
        let mut table = app.world.resource_mut::<InstanceTable>();
        assert_eq!(table.record(1).model_matrix[3][0], 30.0);
        assert_eq!(table.record(1).previous_model_matrix[3][0], 15.0);
        assert_eq!(table.record(0).previous_model_matrix, table.record(0).model_matrix);
        assert_eq!(table.take_dirty_runs(), vec![1..2], "only the moved slot is dirty");
    }

    // Next unchanged frame settles previous_model_matrix to model_matrix.
    sync_and_upload(&mut app.world);
    {
        let batches = app.world.resource::<StaticInstanceBatches>();
        assert!(!batches.draws().next().unwrap().batch.moving);
        drop(batches);
        let mut table = app.world.resource_mut::<InstanceTable>();
        assert_eq!(table.record(1).previous_model_matrix, table.record(1).model_matrix);
        assert_eq!(table.take_dirty_runs(), vec![1..2]);
    }

    // Frame after settling does zero work.
    sync_and_upload(&mut app.world);
    assert!(app.world.resource_mut::<InstanceTable>().take_dirty_runs().is_empty());

    // World space ignores owner WorldTransform3D movement.
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_space(InstanceSpace::World);
    sync_and_upload(&mut app.world);
    // Settle after switching space.
    sync_and_upload(&mut app.world);
    app.world.resource_mut::<InstanceTable>().mark_uploaded();

    // Toggling receive_shadows and shadow_casting_mode at runtime updates
    // both the InstanceTable flags and the StaticInstanceBatch mode in both directions.
    assert_eq!(app.world.resource::<InstanceTable>().record(0).flags, 0);
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_receive_shadows(false);
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
    sync_and_upload(&mut app.world);
    assert_eq!(
        app.world.resource::<InstanceTable>().record(0).flags,
        INSTANCE_FLAG_NO_RECEIVE_SHADOWS
    );
    assert_eq!(
        app.world
            .resource::<StaticInstanceBatches>()
            .draws()
            .next()
            .unwrap()
            .batch
            .shadow_casting_mode,
        ShadowCastingMode::TwoSided
    );
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_receive_shadows(true);
    app.world
        .get_component_mut::<InstancedMeshRenderer>(entity)
        .unwrap()
        .set_shadow_casting_mode(ShadowCastingMode::On);
    sync_and_upload(&mut app.world);
    assert_eq!(app.world.resource::<InstanceTable>().record(0).flags, 0);
    assert_eq!(
        app.world
            .resource::<StaticInstanceBatches>()
            .draws()
            .next()
            .unwrap()
            .batch
            .shadow_casting_mode,
        ShadowCastingMode::On
    );
    app.world.resource_mut::<InstanceTable>().mark_uploaded();
    *app.world.get_component_mut::<WorldTransform3D>(entity).unwrap() = acacia_ecs::engine::world_transform_3d(
        Vector3::new(999.0, 0.0, 0.0).to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    sync_and_upload(&mut app.world);
    assert_eq!(app.world.resource::<InstanceTable>().record(0).model_matrix[3][0], 1.0);
    assert!(app.world.resource_mut::<InstanceTable>().take_dirty_runs().is_empty());

    // Disabling removes the batch and frees slots.
    app.world.set_component_enabled::<InstancedMeshRenderer>(entity, false);
    sync_and_upload(&mut app.world);
    assert!(!app.world.resource::<StaticInstanceBatches>().contains(owner));
    assert_eq!(app.world.resource::<InstanceTable>().record(0).layer_mask, 0);
}

#[test]
fn sync_tracks_runtime_mesh_updates_and_drop() {
    let mut app = setup_app();
    install_instanced_mesh_sync(&mut app.world);
    let small_positions = [
        Vector3::new(-0.5, -0.5, 0.0),
        Vector3::new(0.5, -0.5, 0.0),
        Vector3::new(0.0, 0.5, 0.0),
    ];
    let large_positions = [
        Vector3::new(-5.0, -5.0, 0.0),
        Vector3::new(5.0, -5.0, 0.0),
        Vector3::new(0.0, 5.0, 0.0),
    ];
    let indices = [0u32, 1, 2];

    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: &small_positions,
            indices: &indices,
            ..Default::default()
        })
        .unwrap();

    let entity = app.world.spawn();
    let mut renderer = InstancedMeshRenderer::default()
        .with_mesh(mesh_ref_from_parts(MeshRefParts::Runtime(handle.value())))
        .with_material(MaterialId(AssetId::new()).into())
        .unwrap()
        .with_space(InstanceSpace::World);
    renderer.set_transforms(&[Matrix4x4::IDENTITY]).unwrap();
    app.world.add_component(entity, renderer);

    sync_and_upload(&mut app.world);
    let initial_radius = app.world.resource::<InstanceTable>().record(0).bounds_radius;
    assert!(initial_radius < 2.0);
    assert_eq!(
        app.world
            .resource::<StaticInstanceBatches>()
            .draws()
            .next()
            .unwrap()
            .batch
            .runtime_mesh,
        Some(handle)
    );

    // Updating the runtime mesh updates bounds on the next sync.
    app.world
        .resource_mut::<RuntimeMeshRegistry>()
        .update(
            handle,
            &MeshData {
                positions: &large_positions,
                indices: &indices,
                ..Default::default()
            },
        )
        .unwrap();
    sync_and_upload(&mut app.world);
    let updated_radius = app.world.resource::<InstanceTable>().record(0).bounds_radius;
    assert!(
        updated_radius > 5.0,
        "expected grown bounds radius, got {updated_radius}"
    );

    // Destroying the runtime mesh removes the batch cleanly.
    assert!(app.world.resource_mut::<RuntimeMeshRegistry>().destroy(handle));
    sync_and_upload(&mut app.world);
    assert_eq!(app.world.resource::<StaticInstanceBatches>().draws().count(), 0);
}

#[test]
fn sheared_local_instance_bounding_sphere_encloses_every_transformed_corner() {
    use acacia_core::Aabb3D;
    use bytemuck::Zeroable;

    let mut app = setup_app();
    install_instanced_mesh_sync(&mut app.world);

    let mesh_handle = Handle::new(AssetId::new());
    let mut geometry = acacia_mesh::cube_mesh();
    acacia_mesh::engine::set_bounds(&mut geometry, Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0)));
    acacia_loader::engine::handle_set_loading(&mesh_handle);
    acacia_loader::engine::handle_set_loaded(&mesh_handle, geometry);

    let owner_scale = Vector3::new(10.0, 1.0, 1.0);
    let copy_rot = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, std::f32::consts::FRAC_PI_4);
    let local_mat = Matrix4x4::create_from_quaternion(copy_rot);
    let world_mat = local_mat * Matrix4x4::create_scale(owner_scale);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::ZERO.to_glam(),
            Quaternion::IDENTITY.to_glam(),
            owner_scale.to_glam(),
        ),
    );
    let mut renderer = InstancedMeshRenderer::default()
        .with_material(MaterialId(AssetId::new()).into())
        .unwrap()
        .with_space(InstanceSpace::Local);
    renderer.set_asset_handle(mesh_handle.clone());
    renderer.set_transforms(&[local_mat]).unwrap();
    app.world.add_component(entity, renderer);

    sync_and_upload(&mut app.world);

    let record = *app.world.resource::<InstanceTable>().record(0);
    let center = Vector3::from_array(record.bounds_center);
    let radius = record.bounds_radius;
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = world_mat.to_glam().transform_point3(Vector3::new(sx, sy, sz).to_glam());
                let dist = (corner - center.to_glam()).length();
                assert!(
                    dist <= radius + 1e-4,
                    "InstancedMeshRenderer sphere radius {radius} misses sheared corner {corner:?} (dist {dist})"
                );
            }
        }
    }

    // Same sheared transform through populate_static_instance_bounds must also enclose every corner.
    let mut table = InstanceTable::new();
    let mut batches = StaticInstanceBatches::new();
    let mut raw = crate::InstanceData::zeroed();
    raw.model_matrix = world_mat.to_glam().to_cols_array_2d();
    batches.insert(
        StaticInstanceOwner { entity, key: 42 },
        vec![raw],
        vec![crate::StaticInstanceBatch {
            mesh: mesh_handle,
            runtime_mesh: None,
            material: MaterialId(AssetId::new()),
            range: InstanceRange { first: 0, count: 1 },
            bounds: Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0)),
            shadow_casting_mode: ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    batches.upload(&mut table, |_| 1);
    let static_record = table.record(0);
    let static_center = Vector3::from_array(static_record.bounds_center);
    let static_radius = static_record.bounds_radius;
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = world_mat.to_glam().transform_point3(Vector3::new(sx, sy, sz).to_glam());
                let dist = (corner - static_center.to_glam()).length();
                assert!(
                    dist <= static_radius + 1e-4,
                    "populate_static_instance_bounds radius {static_radius} misses corner {corner:?} (dist {dist})"
                );
            }
        }
    }
}
