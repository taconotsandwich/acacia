use super::*;
use acacia_core::AssetId;
use acacia_render3d::{InstanceData, InstanceRange, StaticInstanceBatch, StaticInstanceOwner};
use bytemuck::Zeroable;

#[test]
fn usages_gathers_renderables_static_batches_and_uninstantiated_store_materials() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<BillboardRenderer>("BillboardRenderer");

    let mat_static_mesh = MaterialId(AssetId::new());
    let mat_lod_handle = MaterialId(AssetId::new());
    let mat_mesh_asset = MaterialId(AssetId::new());
    let mat_billboard = MaterialId(AssetId::new());
    let mat_batch = MaterialId(AssetId::new());
    let mat_uninstantiated = MaterialId(AssetId::new());

    let mut store = MaterialStore::new();
    for id in [
        mat_static_mesh,
        mat_lod_handle,
        mat_mesh_asset,
        mat_billboard,
        mat_batch,
        mat_uninstantiated,
    ] {
        store.insert(id, crate::UnlitMaterial::default());
    }

    let plain_entity = world.spawn();
    let plain_renderer = MeshRenderer::default().with_material(mat_static_mesh.into());
    world.add_component(plain_entity, plain_renderer);
    let plain_handle = acacia_loader::Handle::new(AssetId::new());
    world.add_component(
        plain_entity,
        acacia_render3d::engine::mesh_filter_from_handle(plain_handle),
    );

    let lod_entity = world.spawn();
    let lod_renderer = MeshRenderer::default().with_material(mat_lod_handle.into());
    world.add_component(lod_entity, lod_renderer);
    world.add_component(
        lod_entity,
        acacia_render3d::engine::mesh_filter_with_lod_meshes(
            acacia_render3d::engine::mesh_filter_from_handle(acacia_loader::Handle::new(AssetId::new())),
            vec![acacia_loader::Handle::new(AssetId::new())],
        ),
    );

    let asset_entity = world.spawn();
    let asset_renderer = MeshRenderer::default().with_material(mat_mesh_asset.into());
    world.add_component(asset_entity, asset_renderer);
    let mut lod_mesh = acacia_mesh::cube_mesh();
    acacia_mesh::engine::lods_mut(&mut lod_mesh).push(acacia_mesh::LodLevel {
        mesh: acacia_mesh::cube_mesh(),
        screen_threshold: 0.25,
        source_vertices: Vec::new(),
    });
    let loaded_handle = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loaded_handle);
    acacia_loader::engine::handle_set_loaded(&loaded_handle, lod_mesh);
    world.add_component(
        asset_entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded_handle),
    );

    let bb_entity = world.spawn();
    let bb_renderer = BillboardRenderer::default().with_material(mat_billboard.into());
    world.add_component(bb_entity, bb_renderer);

    let mut batches = StaticInstanceBatches::new();
    batches.insert(
        StaticInstanceOwner {
            entity: plain_entity,
            key: 0,
        },
        vec![InstanceData::zeroed()],
        vec![StaticInstanceBatch {
            mesh: acacia_loader::Handle::new(AssetId::new()),
            runtime_mesh: None,
            material: mat_batch,
            range: InstanceRange { first: 0, count: 1 },
            bounds: acacia_core::Aabb3D::ZERO,
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    let mut table = acacia_render3d::InstanceTable::new();
    batches.upload(&mut table, |_| 1);
    world.insert_resource(batches);

    world.insert_resource(store);
    let found = usages(&world);
    assert!(found.contains(&Usage {
        material: mat_static_mesh,
        crossfade: false,
    }));
    assert!(found.contains(&Usage {
        material: mat_lod_handle,
        crossfade: true,
    }));
    assert!(found.contains(&Usage {
        material: mat_mesh_asset,
        crossfade: true,
    }));
    assert!(found.contains(&Usage {
        material: mat_billboard,
        crossfade: false,
    }));
    assert!(found.contains(&Usage {
        material: mat_batch,
        crossfade: false,
    }));
    assert!(found.contains(&Usage {
        material: mat_uninstantiated,
        crossfade: false,
    }));
}

#[test]
fn warmup_policy_flags_gate_crossfade_variants() {
    assert_eq!(
        crossfade_flags(Usage {
            material: MaterialId(AssetId::NIL),
            crossfade: false,
        }),
        &[false]
    );
    assert_eq!(
        crossfade_flags(Usage {
            material: MaterialId(AssetId::NIL),
            crossfade: true,
        }),
        &[false, true]
    );
}
