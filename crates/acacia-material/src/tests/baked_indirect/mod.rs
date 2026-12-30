use super::*;
use acacia_core::{Aabb3D, AssetId};
use acacia_render3d::{InstanceData, InstanceRange, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner};
use bytemuck::Zeroable;

#[test]
fn set_static_gi_forwards_indices_to_static_instance_batches() {
    let mut world = World::new();
    let owner_entity = world.spawn();
    let mut batches = StaticInstanceBatches::new();
    let mut table = acacia_render3d::InstanceTable::new();
    let mut record = InstanceData::zeroed();
    record.entity_index = owner_entity.index();
    let mut geometry = acacia_mesh::cube_mesh();
    let uvs = acacia_mesh::engine::uvs(&geometry).to_vec();
    let vertex_count = geometry.vertex_count();
    *acacia_mesh::engine::uv_sets_mut(&mut geometry) = vec![uvs, vec![[0.25, 0.75]; vertex_count]];
    let mesh = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, geometry);
    batches.insert(
        StaticInstanceOwner {
            entity: owner_entity,
            key: 0,
        },
        vec![record],
        vec![StaticInstanceBatch {
            mesh,
            runtime_mesh: None,
            material: acacia_render3d::MaterialId(AssetId::NIL),
            range: InstanceRange { first: 0, count: 1 },
            bounds: Aabb3D::ZERO,
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
    assert_eq!(batches.upload(&mut table, |_| 1), 1);
    assert_eq!(batches.pending_upload_count(), 0);
    world.insert_resource(batches);

    let indices = [(owner_entity.index(), 7)].into_iter().collect();
    set_static_gi(&mut world, &indices);

    let mut batches = world.remove_resource::<StaticInstanceBatches>().unwrap();
    assert_eq!(batches.pending_upload_count(), 1);
    assert_eq!(batches.upload(&mut table, |_| 1), 1);
}
