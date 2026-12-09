use super::*;
use acacia_core::AssetId;
use acacia_render3d::{InstanceData, InstanceRange, StaticInstanceBatch, StaticInstanceOwner};
use bytemuck::Zeroable;

#[test]
fn usages_gathers_renderables_static_batches_and_uninstantiated_store_materials() {
    let mut world = World::new();
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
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
    let plain_renderer = MeshRenderer3D {
        material: mat_static_mesh,
        ..Default::default()
    };
    world.add_component(plain_entity, plain_renderer);
    let plain_handle = acacia_loader::Handle::new(AssetId::new());
    world.add_component(
        plain_entity,
        MeshFilter3D {
            mesh: plain_handle,
            lod_meshes: Vec::new(),
        },
    );

    let lod_entity = world.spawn();
    let lod_renderer = MeshRenderer3D {
        material: mat_lod_handle,
        ..Default::default()
    };
    world.add_component(lod_entity, lod_renderer);
    world.add_component(
        lod_entity,
        MeshFilter3D {
            mesh: acacia_loader::Handle::new(AssetId::new()),
            lod_meshes: vec![acacia_loader::Handle::new(AssetId::new())],
        },
    );

    let asset_entity = world.spawn();
    let asset_renderer = MeshRenderer3D {
        material: mat_mesh_asset,
        ..Default::default()
    };
    world.add_component(asset_entity, asset_renderer);
    let mut lod_mesh = acacia_mesh::cube_mesh();
    lod_mesh.lods.push(acacia_mesh::LodLevel {
        mesh: acacia_mesh::cube_mesh(),
        screen_threshold: 0.25,
    });
    let loaded_handle = acacia_loader::Handle::new(AssetId::new());
    loaded_handle.set_loading();
    loaded_handle.set_loaded(lod_mesh);
    world.add_component(
        asset_entity,
        MeshFilter3D {
            mesh: loaded_handle,
            lod_meshes: Vec::new(),
        },
    );

    let bb_entity = world.spawn();
    let bb_renderer = BillboardRenderer {
        material: mat_billboard,
        ..Default::default()
    };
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
            material: mat_batch,
            range: InstanceRange { first: 0, count: 1 },
            bounds: acacia_core::Aabb3D::ZERO,
            casts_shadows: false,
        }],
    );
    let mut table = acacia_render3d::InstanceTable::new();
    batches.upload(&mut table, |_| 1);
    world.insert_resource(batches);

    let found = usages(&world, &store);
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
fn warmup_policy_flags_gate_crossfade_and_gpu_driven_variants() {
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

    let mut world = World::new();
    assert_eq!(warms_gpu_driven_unlit(&world, false, false), (false, false));
    assert!(!warms_gpu_driven_lit(&world, false));

    world.insert_resource(crate::GpuDrivenUnlitConfig { enabled: true });
    world.insert_resource(crate::draw::BindlessDraw { enabled: true });
    world.insert_resource(crate::GpuDrivenLitConfig { enabled: true });

    assert_eq!(warms_gpu_driven_unlit(&world, false, false), (true, true));
    assert_eq!(warms_gpu_driven_unlit(&world, true, false), (false, false));
    assert_eq!(warms_gpu_driven_unlit(&world, false, true), (false, false));
    assert!(warms_gpu_driven_lit(&world, false));
    assert!(!warms_gpu_driven_lit(&world, true));
}
