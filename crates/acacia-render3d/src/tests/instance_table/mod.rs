use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_ecs::{Borrow, RenderLayers, World, WorldTransform3D};
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

use super::{InstanceTable, install_instance_table, sync_instance_table};
use crate::components::{BillboardRenderer, MaterialId, MeshRenderer};
use crate::instance_buffer::{InstanceData, hash_material_id};
use crate::lod::{LodCrossfade, LodIndex};
use crate::static_instances::InstanceRange;

mod frame;

fn world() -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    install_instance_table(&mut world);
    world
}

fn at(position: Vec3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position, glam::Quat::IDENTITY, glam::Vec3::ONE)
}

fn model(transform: &WorldTransform3D) -> [[f32; 4]; 4] {
    Mat4::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    )
    .to_cols_array_2d()
}

fn spawn_mesh(world: &mut World, transform: WorldTransform3D) -> Entity {
    let entity = world.spawn();
    world.insert(entity, transform);
    world.insert(entity, MeshRenderer::default());
    entity
}

fn move_to(world: &mut World, entity: Entity, position: Vec3) {
    let mut global = world.get_component_mut::<WorldTransform3D>(entity).unwrap();
    *global = acacia_ecs::engine::world_transform_3d(position, global.rotation().to_glam(), global.scale().to_glam());
}

/// Sync, then forget the queued writes as the GPU upload would.
fn frame(world: &mut World) -> usize {
    sync_instance_table(world);
    let mut table = world.resource_mut::<InstanceTable>();
    let written = table.pending_upload_count();
    table.mark_uploaded();
    written
}

fn table(world: &World) -> Borrow<'_, InstanceTable> {
    world.resource::<InstanceTable>()
}

#[test]
fn sync_writes_one_record_per_renderable_entity() {
    let mut world = world();
    let transform = acacia_ecs::engine::world_transform_3d(
        Vec3::new(1.0, 2.0, 3.0),
        Quat::from_rotation_y(0.5),
        Vec3::new(2.0, 1.0, 0.5),
    );
    let mesh = spawn_mesh(&mut world, transform);
    world.insert(mesh, RenderLayers(0b100));
    world.insert(mesh, LodIndex(2));
    let material = world.get_component::<MeshRenderer>(mesh).unwrap().material;
    let unrendered = world.spawn();
    world.insert(unrendered, at(Vec3::ZERO));

    assert_eq!(frame(&mut world), 1);

    let table = table(&world);
    assert_eq!(table.slot_of(unrendered), None);
    let record = table.record(table.slot_of(mesh).unwrap());
    assert_eq!(record.model_matrix, model(&transform));
    assert_eq!(
        record.previous_model_matrix,
        model(&transform),
        "a new record starts without motion"
    );
    assert_eq!(record.entity_index, mesh.index());
    assert_eq!(record.material_id, hash_material_id(&material));
    assert_eq!(record.layer_mask, 0b100);
    assert_eq!(record.lod_level, 2);
}

#[test]
fn records_without_render_layers_carry_the_default_layer() {
    let mut world = world();
    let mesh = spawn_mesh(&mut world, at(Vec3::ZERO));
    frame(&mut world);
    let slot = table(&world).slot_of(mesh).unwrap();
    assert_eq!(table(&world).record(slot).layer_mask, RenderLayers::DEFAULT.0);

    world.insert(mesh, RenderLayers(0b10));
    assert_eq!(frame(&mut world), 1);
    assert_eq!(table(&world).record(slot).layer_mask, 0b10);
}

#[test]
fn unchanged_entities_are_not_rewritten() {
    let mut world = world();
    let still = spawn_mesh(&mut world, at(Vec3::X));
    let moving = spawn_mesh(&mut world, at(Vec3::Y));
    assert_eq!(frame(&mut world), 2);
    assert_eq!(frame(&mut world), 0, "nothing changed");

    move_to(&mut world, moving, Vec3::Z);
    assert_eq!(frame(&mut world), 1, "only the mover is rewritten");
    let table = table(&world);
    assert!(!table.is_moving(table.slot_of(still).unwrap()));
    assert!(table.is_moving(table.slot_of(moving).unwrap()));
}

#[test]
fn a_mover_settles_the_frame_after_it_stops() {
    let mut world = world();
    let mesh = spawn_mesh(&mut world, at(Vec3::ZERO));
    frame(&mut world);
    let slot = table(&world).slot_of(mesh).unwrap();

    move_to(&mut world, mesh, Vec3::X);
    assert_eq!(frame(&mut world), 1);
    let record = *table(&world).record(slot);
    assert_eq!(record.previous_model_matrix, model(&at(Vec3::ZERO)));
    assert_eq!(record.model_matrix, model(&at(Vec3::X)));

    move_to(&mut world, mesh, Vec3::Y);
    assert_eq!(frame(&mut world), 1);
    let record = *table(&world).record(slot);
    assert_eq!(record.previous_model_matrix, model(&at(Vec3::X)));
    assert_eq!(record.model_matrix, model(&at(Vec3::Y)));

    assert_eq!(
        frame(&mut world),
        1,
        "the frame after the entity stops rewrites its previous matrix"
    );
    let record = *table(&world).record(slot);
    assert_eq!(record.previous_model_matrix, model(&at(Vec3::Y)));
    assert!(!table(&world).is_moving(slot));
    assert_eq!(frame(&mut world), 0, "a settled entity is not rewritten");
}

#[test]
fn a_teleport_starts_the_destination_without_motion() {
    let mut world = world();
    let mesh = spawn_mesh(&mut world, at(Vec3::ZERO));
    frame(&mut world);
    let slot = table(&world).slot_of(mesh).unwrap();

    let destination = at(Vec3::splat(50.0));
    move_to(&mut world, mesh, destination.position().to_glam());
    sync_instance_table(&mut world);
    let mut table = world.resource_mut::<InstanceTable>();
    table.apply_teleports(std::iter::once((mesh, Mat4::from_cols_array_2d(&model(&destination)))));
    let record = *table.record(slot);
    assert_eq!(record.model_matrix, model(&destination));
    assert_eq!(record.previous_model_matrix, model(&destination));
    assert!(!table.is_moving(slot));
    table.mark_uploaded();
    assert_eq!(frame(&mut world), 0, "a teleported entity has nothing to settle");
}

#[test]
fn removing_the_renderer_or_despawning_frees_the_slot() {
    let mut world = world();
    let removed = spawn_mesh(&mut world, at(Vec3::X));
    let despawned = spawn_mesh(&mut world, at(Vec3::Y));
    frame(&mut world);
    let removed_slot = table(&world).slot_of(removed).unwrap();
    let despawned_slot = table(&world).slot_of(despawned).unwrap();

    assert!(world.remove_component::<MeshRenderer>(removed));
    assert!(world.despawn(despawned));
    assert_eq!(frame(&mut world), 2);
    let table_ref = table(&world);
    assert_eq!(table_ref.slot_of(removed), None);
    assert_eq!(table_ref.slot_of(despawned), None);
    for slot in [removed_slot, despawned_slot] {
        assert_eq!(
            bytemuck::bytes_of(table_ref.record(slot)),
            bytemuck::bytes_of(&InstanceData::zeroed()),
            "a free slot is cleared, so no view draws it"
        );
    }
    drop(table_ref);

    let reused = spawn_mesh(&mut world, at(Vec3::Z));
    frame(&mut world);
    let slot = table(&world).slot_of(reused).unwrap();
    assert!([removed_slot, despawned_slot].contains(&slot));
    assert_eq!(table(&world).len(), 2, "freed slots are reused before growing");
}

#[test]
fn inactive_entities_and_disabled_renderers_hold_no_slot() {
    let mut world = world();
    let deactivated = spawn_mesh(&mut world, at(Vec3::X));
    let disabled = spawn_mesh(&mut world, at(Vec3::Y));
    let spawned_inactive = spawn_mesh(&mut world, at(Vec3::Z));
    world.set_active(spawned_inactive, false);
    frame(&mut world);
    assert_eq!(table(&world).slot_of(spawned_inactive), None);
    assert_eq!(table(&world).entity_count(), 2);

    world.set_active(deactivated, false);
    assert!(world.set_component_enabled::<MeshRenderer>(disabled, false));
    frame(&mut world);
    assert_eq!(table(&world).slot_of(deactivated), None);
    assert_eq!(table(&world).slot_of(disabled), None);
    assert_eq!(table(&world).entity_count(), 0);

    move_to(&mut world, deactivated, Vec3::splat(4.0));
    world.set_active(deactivated, true);
    assert!(world.set_component_enabled::<MeshRenderer>(disabled, true));
    frame(&mut world);
    let table = table(&world);
    assert_eq!(table.entity_count(), 2);
    let record = table.record(table.slot_of(deactivated).unwrap());
    assert_eq!(record.model_matrix, model(&at(Vec3::splat(4.0))));
    assert_eq!(
        record.previous_model_matrix, record.model_matrix,
        "a reactivated entity starts without motion"
    );
    assert!(table.slot_of(disabled).is_some());
}

#[test]
fn billboards_sync_base_extents_settle_motion_and_support_teleports() {
    use crate::instance_buffer::{
        INSTANCE_FLAG_BILLBOARD, billboard_bounding_radius, billboard_extents, billboard_instance_matrix,
    };
    use glam::Vec2;

    let mut world = world();
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(1.0, 2.0, 3.0),
            Quat::from_rotation_y(0.7),
            Vec3::new(2.0, 3.0, 4.0),
        ),
    );
    let material = MaterialId(AssetId::new());
    world.insert(
        entity,
        BillboardRenderer {
            material,
            size: Vector2::new(5.0, 7.0),
            ..BillboardRenderer::default()
        },
    );
    frame(&mut world);

    let slot = table(&world).slot_of(entity).unwrap();
    let expected_first = billboard_instance_matrix(Vec3::new(1.0, 2.0, 3.0), Vec2::new(10.0, 21.0)).to_cols_array_2d();
    {
        let record = *table(&world).record(slot);
        assert_eq!(record.flags, INSTANCE_FLAG_BILLBOARD);
        assert_eq!(record.bounds_center, [1.0, 2.0, 3.0]);
        assert_eq!(
            record.bounds_radius,
            billboard_bounding_radius(Vec2::new(5.0, 7.0), Vec3::new(2.0, 3.0, 4.0))
        );
        assert_eq!(record.model_matrix, expected_first);
        assert_eq!(record.previous_model_matrix, expected_first);
        assert!(!table(&world).is_moving(slot));
    }

    // Steady frames with no component change queue zero uploads.
    assert_eq!(frame(&mut world), 0);

    // Moving the billboard updates model_matrix, retains previous_model_matrix, and settles next frame.
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(4.0, 5.0, 6.0), Quat::IDENTITY, Vec3::new(2.0, 3.0, 4.0)),
    );
    assert_eq!(frame(&mut world), 1);
    let expected_second = billboard_instance_matrix(Vec3::new(4.0, 5.0, 6.0), Vec2::new(10.0, 21.0)).to_cols_array_2d();
    {
        let t = table(&world);
        assert!(t.is_moving(slot));
        assert_eq!(t.record(slot).model_matrix, expected_second);
        assert_eq!(t.record(slot).previous_model_matrix, expected_first);
    }
    assert_eq!(frame(&mut world), 1, "settling frame rewrites previous_model_matrix");
    assert_eq!(frame(&mut world), 0);
    assert!(!table(&world).is_moving(slot));
    assert_eq!(table(&world).record(slot).previous_model_matrix, expected_second);

    // Resizing the billboard updates stored size so a subsequent teleport uses the updated size.
    world.insert(
        entity,
        BillboardRenderer {
            material,
            size: Vector2::new(8.0, 9.0),
            ..BillboardRenderer::default()
        },
    );
    assert_eq!(frame(&mut world), 1);

    let teleport_pose = acacia_ecs::engine::world_transform_3d(
        Vec3::new(10.0, 20.0, 30.0),
        Quat::from_rotation_z(0.5),
        Vec3::new(3.0, 2.0, 1.0),
    );
    let teleport_mat = Mat4::from_scale_rotation_translation(
        teleport_pose.scale().to_glam(),
        teleport_pose.rotation().to_glam(),
        teleport_pose.position().to_glam(),
    );
    // Teleport followed by a post-teleport move in the same frame preserves motion from destination.
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(12.0, 20.0, 30.0),
            teleport_pose.rotation().to_glam(),
            teleport_pose.scale().to_glam(),
        ),
    );
    sync_instance_table(&mut world);
    world
        .resource_mut::<InstanceTable>()
        .apply_teleports(std::iter::once((entity, teleport_mat)));
    let expected_teleport_prev = billboard_instance_matrix(
        Vec3::new(10.0, 20.0, 30.0),
        billboard_extents(Vec2::new(8.0, 9.0), Vec3::new(3.0, 2.0, 1.0)),
    )
    .to_cols_array_2d();
    assert_eq!(table(&world).record(slot).previous_model_matrix, expected_teleport_prev);
    assert!(table(&world).is_moving(slot));
    frame(&mut world);
    assert!(!table(&world).is_moving(slot));

    // Replacing a crossfading mesh renderer with a billboard clears crossfade and resets flags,
    // and switching back to a mesh clears INSTANCE_FLAG_BILLBOARD.
    let switched = spawn_mesh(&mut world, at(Vec3::X));
    frame(&mut world);
    let switched_slot = table(&world).slot_of(switched).unwrap();
    assert_eq!(table(&world).record(switched_slot).flags, 0);
    assert!(
        world
            .resource_mut::<InstanceTable>()
            .set_crossfade(switched, 0.35)
            .is_some()
    );
    world.remove::<MeshRenderer>(switched);
    world.insert(
        switched,
        BillboardRenderer {
            material,
            size: Vector2::splat(2.0),
            ..BillboardRenderer::default()
        },
    );
    frame(&mut world);
    assert_eq!(table(&world).crossfade_slot_of(switched), None);
    assert_eq!(table(&world).record(switched_slot).flags, INSTANCE_FLAG_BILLBOARD);
    assert!(!table(&world).is_moving(switched_slot));

    world.remove::<BillboardRenderer>(switched);
    world.insert(
        switched,
        MeshRenderer {
            material,
            ..MeshRenderer::default()
        },
    );
    frame(&mut world);
    assert_eq!(table(&world).record(switched_slot).flags, 0);
    assert!(!table(&world).is_moving(switched_slot));
}

#[test]
fn static_ranges_reuse_freed_slots_first() {
    let mut table = InstanceTable::new();
    let first = table.allocate_range(3);
    let second = table.allocate_range(2);
    assert_eq!(first, InstanceRange { first: 0, count: 3 });
    assert_eq!(second, InstanceRange { first: 3, count: 2 });

    let mut record = InstanceData::zeroed();
    record.layer_mask = 1;
    table.write_range(first.first, &[record; 3]);
    table.free_range(first);
    assert!(table.records()[..3].iter().all(|record| record.layer_mask == 0));

    assert_eq!(table.allocate_range(2), InstanceRange { first: 0, count: 2 });
    assert_eq!(table.allocate_range(2), InstanceRange { first: 5, count: 2 });
    assert_eq!(table.allocate_range(1), InstanceRange { first: 2, count: 1 });
    assert_eq!(table.allocate_range(0), InstanceRange::default());
    assert_eq!(table.len(), 7);
}

#[test]
fn crossfading_entities_hold_a_secondary_incoming_slot_until_cleared() {
    let mut world = world();
    let entity = spawn_mesh(&mut world, at(Vec3::X));
    world.insert(entity, LodIndex(1));
    world.insert(entity, LodCrossfade(0.25));
    let billboard = world.spawn();
    world.insert(billboard, at(Vec3::ZERO));
    world.insert(billboard, BillboardRenderer::default());
    frame(&mut world);

    let primary = table(&world).slot_of(entity).unwrap();
    let missing = Entity::new(999, 1);
    {
        let mut t = world.resource_mut::<InstanceTable>();
        assert_eq!(t.crossfade_slot_of(entity), None);
        assert_eq!(t.crossfade_slot_of(missing), None);
        assert_eq!(t.set_crossfade(missing, 0.25), None);
        assert_eq!(t.set_crossfade(billboard, 0.25), None);

        let incoming = t.set_crossfade(entity, 0.25).expect("mesh crossfade allocates slot");
        assert_ne!(incoming, primary);
        assert_eq!(t.crossfade_slot_of(entity), Some(incoming));
        assert_eq!(t.record(primary).crossfade_factor, 0.25);
        assert_eq!(t.record(incoming).crossfade_factor, -0.25);
        assert_eq!(t.record(incoming).lod_level, 2);
        assert_eq!(t.record(incoming).entity_index, entity.index());
        t.mark_uploaded();

        assert_eq!(t.set_crossfade(entity, 0.25), Some(incoming));
        assert_eq!(t.pending_upload_count(), 0, "unchanged factor queues no upload");

        t.clear_crossfade(missing);
        t.clear_crossfade(entity);
        assert_eq!(t.crossfade_slot_of(entity), None);
        assert_eq!(t.record(primary).crossfade_factor, 0.0);
        assert_eq!(
            bytemuck::bytes_of(t.record(incoming)),
            bytemuck::bytes_of(&InstanceData::zeroed())
        );
        t.clear_crossfade(entity);
        t.mark_uploaded();
        assert_eq!(t.pending_upload_count(), 0);

        let reused = t.set_crossfade(entity, 0.5).unwrap();
        assert_eq!(reused, incoming);
    }

    // Clearing LodCrossfade to 0.0 in ECS clears the secondary slot on sync.
    world.insert(entity, LodCrossfade(0.0));
    frame(&mut world);
    {
        let t = table(&world);
        assert_eq!(t.crossfade_slot_of(entity), None);
        assert_eq!(t.record(primary).crossfade_factor, 0.0);
    }

    // Despawning a crossfading entity frees both primary and incoming slots.
    world.insert(entity, LodCrossfade(0.4));
    let incoming = world
        .resource_mut::<InstanceTable>()
        .set_crossfade(entity, 0.4)
        .unwrap();
    assert!(world.despawn(entity));
    frame(&mut world);
    let t = table(&world);
    assert_eq!(t.slot_of(entity), None);
    assert_eq!(t.crossfade_slot_of(entity), None);
    for slot in [primary, incoming] {
        assert_eq!(
            bytemuck::bytes_of(t.record(slot)),
            bytemuck::bytes_of(&InstanceData::zeroed())
        );
    }
}

#[test]
fn table_buffer_descriptor_and_cpu_metadata_operations() {
    use super::table_buffer_descriptor;
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch};
    use acacia_rhi::BufferUsages;

    let desc = table_buffer_descriptor(3);
    assert_eq!(desc.size, 3 * std::mem::size_of::<InstanceData>() as u64);
    assert_eq!(
        desc.usage,
        BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC
    );

    let mut table = InstanceTable::new();
    assert!(table.is_empty());

    let range = table.allocate_range(5);
    assert!(!table.is_empty());
    assert_eq!(range, InstanceRange { first: 0, count: 5 });
    table.free_range(range);
    table.mark_uploaded();

    // Allocating 2 from 5 leaves 3 (5 - 2 = 3 != 5 / 2 = 2), so 3 fits without growing.
    assert_eq!(table.allocate_range(2), InstanceRange { first: 0, count: 2 });
    assert_eq!(table.allocate_range(3), InstanceRange { first: 2, count: 3 });
    assert_eq!(table.len(), 5);

    table.mark_uploaded();
    table.set_gi(3, 42);
    assert_eq!(table.record(3).gi_index, 42);
    assert_eq!(table.pending_upload_count(), 1);

    let mut scratch = InstanceTable::new();
    let _ = scratch.allocate_range(12);
    scratch.mark_uploaded();
    for slot in [5, 1, 8, 2, 7, 9] {
        scratch.set_gi(slot, slot + 10);
    }
    assert_eq!(scratch.take_dirty_runs(), [1..3, 5..6, 7..10]);
    assert_eq!(scratch.pending_upload_count(), 0);

    // Without GpuDevice, upload_instance_table must return early even when all
    // GPU store resources exist.
    use super::sync::can_upload_instance_table;
    assert!(can_upload_instance_table(true, true, true, true));
    assert!(!can_upload_instance_table(false, true, true, true));
    assert!(!can_upload_instance_table(true, false, true, true));
    assert!(!can_upload_instance_table(true, true, false, true));
    assert!(!can_upload_instance_table(true, true, true, false));
    let mut world = world();
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(BindGroupStore::new());
    super::upload_instance_table(&mut world);
}

#[test]
fn gpu_init_and_upload_planning_compute_growth_offsets_and_counts() {
    use super::{GpuInitPlan, INSTANCE_DATA_SIZE, TableUploadPlan, UploadWrite, plan_gpu_init, plan_table_upload};
    use acacia_gpu::GpuBindGroupLayoutId;

    let layout_a = GpuBindGroupLayoutId::from_parts(1, 1).unwrap();
    let layout_b = GpuBindGroupLayoutId::from_parts(2, 1).unwrap();
    assert_eq!(
        plan_gpu_init(None, layout_a, 100, u32::MAX),
        GpuInitPlan::Create { capacity: 256 }
    );
    assert_eq!(
        plan_gpu_init(Some(layout_a), layout_a, 100, u32::MAX),
        GpuInitPlan::Keep
    );
    assert_eq!(
        plan_gpu_init(Some(layout_a), layout_b, 100, u32::MAX),
        GpuInitPlan::Rebind
    );

    let mut table = InstanceTable::new();
    let _ = table.allocate_range(4);
    table.mark_uploaded();
    assert_eq!(table.pending_upload_count(), 0);
    table.mark_all_dirty();
    assert_eq!(table.pending_upload_count(), 4);
    assert_eq!(table.take_dirty_runs(), std::iter::once(0..4).collect::<Vec<_>>());

    let _ = table.allocate_range(6);
    table.mark_uploaded();
    table.set_gi(2, 11);
    table.set_gi(5, 12);
    table.set_gi(6, 13);

    assert_eq!(
        plan_table_upload(256, 10, u32::MAX, || table.take_dirty_runs()),
        TableUploadPlan::Writes {
            writes: vec![
                UploadWrite {
                    byte_offset: 2 * INSTANCE_DATA_SIZE,
                    start: 2,
                    end: 3,
                },
                UploadWrite {
                    byte_offset: 5 * INSTANCE_DATA_SIZE,
                    start: 5,
                    end: 7,
                },
            ],
            total_records: 3,
        }
    );
    assert_eq!(
        plan_table_upload(256, 256, u32::MAX, || std::iter::once(0..1).collect()),
        TableUploadPlan::Writes {
            writes: vec![UploadWrite {
                byte_offset: 0,
                start: 0,
                end: 1,
            }],
            total_records: 1,
        }
    );
    assert_eq!(
        plan_table_upload(256, 257, u32::MAX, || unreachable!("growth skips dirty runs")),
        TableUploadPlan::Grow {
            new_capacity: 512,
            record_count: 257,
        }
    );
}

#[test]
fn sync_populates_bounding_spheres_for_meshes_skins_and_billboards() {
    use crate::components::MeshFilter;
    use crate::skinned_mesh::SkinnedMeshRenderer;
    use acacia_core::Aabb3D;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    let mesh_with_bounds = |min: Vec3, max: Vec3| -> Handle<Mesh> {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
                positions: vec![min.to_array(), max.to_array()],
                bounds: Aabb3D::new(min.to_script(), max.to_script()),
                ..Default::default()
            }),
        );
        handle
    };

    let mut world = world();
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");

    let base_mesh = mesh_with_bounds(Vec3::splat(-1.0), Vec3::splat(1.0));
    let lod1_mesh = mesh_with_bounds(Vec3::ZERO, Vec3::splat(4.0));

    let mesh_entity = world.spawn();
    world.insert(
        mesh_entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY, Vec3::splat(2.0)),
    );
    world.insert(
        mesh_entity,
        MeshFilter {
            mesh: base_mesh.clone(),
            runtime_mesh: None,
            lod_meshes: vec![lod1_mesh],
        },
    );
    world.insert(mesh_entity, MeshRenderer::default());

    let skinned_entity = world.spawn();
    world.insert(skinned_entity, at(Vec3::new(0.0, 5.0, 0.0)));
    world.insert(skinned_entity, MeshFilter::from_asset_handle(base_mesh.clone()));
    world.insert(skinned_entity, MeshRenderer::default());
    let mut skin = SkinnedMeshRenderer::default();
    skin.set_skinning(
        vec![Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)).to_script()],
        acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }])
            .expect("one influence"),
    );
    world.insert(skinned_entity, skin);

    let billboard = world.spawn();
    world.insert(
        billboard,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-3.0, 2.0, 1.0), Quat::IDENTITY, Vec3::new(2.0, 0.0, 0.0)),
    );
    world.insert(
        billboard,
        BillboardRenderer {
            size: Vector2::new(4.0, 2.0),
            ..BillboardRenderer::default()
        },
    );

    frame(&mut world);
    {
        let t = table(&world);
        let mesh_rec = t.record(t.slot_of(mesh_entity).unwrap());
        assert_eq!(mesh_rec.bounds_center, [10.0, 0.0, 0.0]);
        assert!((mesh_rec.bounds_radius - Vec3::splat(1.0).length() * 2.0).abs() < 1e-5);

        let skin_rec = t.record(t.slot_of(skinned_entity).unwrap());
        assert_eq!(skin_rec.bounds_center, [10.0, 5.0, 0.0]);
        assert!((skin_rec.bounds_radius - Vec3::new(11.0, 1.0, 1.0).length()).abs() < 1e-5);

        let bb_rec = t.record(t.slot_of(billboard).unwrap());
        assert_eq!(bb_rec.bounds_center, [-3.0, 2.0, 1.0]);
        assert!((bb_rec.bounds_radius - 4.0).abs() < 1e-5);
    }

    // Switching LOD updates bounds to the selected LOD mesh.
    world.insert(mesh_entity, LodIndex(1));
    frame(&mut world);
    {
        let t = table(&world);
        let mesh_rec = t.record(t.slot_of(mesh_entity).unwrap());
        assert_eq!(mesh_rec.bounds_center, [14.0, 4.0, 4.0]);
        assert!((mesh_rec.bounds_radius - Vec3::splat(2.0).length() * 2.0).abs() < 1e-5);
    }

    // Disabling SkinnedMeshRenderer falls back to the unskinned mesh bounds.
    assert!(world.set_component_enabled::<SkinnedMeshRenderer>(skinned_entity, false));
    frame(&mut world);
    {
        let t = table(&world);
        let skin_rec = t.record(t.slot_of(skinned_entity).unwrap());
        assert_eq!(skin_rec.bounds_center, [0.0, 5.0, 0.0]);
    }

    // Non-finite billboard sizes sanitize to 1.0 before computing radius.
    world.get_component_mut::<BillboardRenderer>(billboard).unwrap().size = Vector2::new(f32::NAN, f32::INFINITY);
    frame(&mut world);
    let t = table(&world);
    let bb_rec = t.record(t.slot_of(billboard).unwrap());
    assert!((bb_rec.bounds_radius - 1.0).abs() < 1e-5);
}

#[test]
fn a_vertex_override_keeps_the_primary_mesh_bounds_at_every_level() {
    use crate::components::MeshFilter;
    use crate::gpu_mesh::MeshVertexOverrideStore;
    use acacia_core::Aabb3D;
    use acacia_gpu::GpuBufferId;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    let mesh_with_bounds = |min: Vec3, max: Vec3| -> Handle<Mesh> {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
                positions: vec![min.to_array(), max.to_array()],
                bounds: Aabb3D::new(min.to_script(), max.to_script()),
                ..Default::default()
            }),
        );
        handle
    };
    let mut world = world();
    world.register_component::<MeshFilter>("MeshFilter");
    let primary = mesh_with_bounds(Vec3::splat(-1.0), Vec3::splat(1.0));
    let level = mesh_with_bounds(Vec3::ZERO, Vec3::splat(4.0));
    let spawn_at_level_one = |world: &mut World| {
        let entity = spawn_mesh(world, at(Vec3::ZERO));
        world.insert(
            entity,
            MeshFilter {
                mesh: primary.clone(),
                runtime_mesh: None,
                lod_meshes: vec![level.clone()],
            },
        );
        world.insert(entity, LodIndex(1));
        entity
    };
    let overridden = spawn_at_level_one(&mut world);
    let plain = spawn_at_level_one(&mut world);
    let mut overrides = MeshVertexOverrideStore::new();
    overrides.insert(overridden, GpuBufferId::PLACEHOLDER);
    world.insert_resource(overrides);

    frame(&mut world);
    let t = table(&world);
    let sphere = |entity: Entity| {
        let record = t.record(t.slot_of(entity).unwrap());
        (record.bounds_center, record.bounds_radius)
    };
    assert_eq!(
        sphere(overridden),
        ([0.0; 3], Vec3::splat(1.0).length()),
        "the override's primary mesh, which the entity draws"
    );
    assert_eq!(sphere(plain), ([2.0; 3], Vec3::splat(2.0).length()), "the level's mesh");
}

#[test]
fn initialize_gpu_rebinds_changed_layout_and_propagates_errors() {
    use acacia_gpu::{BindGroupStore, BufferStore, GpuBindGroupLayoutId};

    use super::create_instance_table_layout;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let layout_a = create_instance_table_layout(&gpu, &mut bind_groups);
    let layout_b = create_instance_table_layout(&gpu, &mut bind_groups);

    let mut table = InstanceTable::new();
    table
        .initialize_gpu(&gpu, &mut buffers, &mut bind_groups, layout_a)
        .unwrap();
    table
        .initialize_gpu(&gpu, &mut buffers, &mut bind_groups, layout_b)
        .unwrap();

    let err = table.initialize_gpu(&gpu, &mut buffers, &mut bind_groups, GpuBindGroupLayoutId::PLACEHOLDER);
    assert!(err.is_err());
}

#[test]
fn override_slot_persists_across_sync_billboard_crossfade_and_activation() {
    use crate::instance_buffer::{INSTANCE_FLAG_BILLBOARD, instance_low_flags, instance_override_slot};

    let mut world = world();
    let entity = spawn_mesh(&mut world, at(Vec3::ZERO));
    frame(&mut world);

    world.resource_mut::<InstanceTable>().set_override_slot(entity, 13);
    let slot = table(&world).slot_of(entity).unwrap();
    assert_eq!(instance_override_slot(table(&world).record(slot).flags), 13);
    assert_eq!(instance_low_flags(table(&world).record(slot).flags), 0);

    // Moving the entity rebuilds its record and preserves the override slot.
    *world.get_component_mut::<WorldTransform3D>(entity).unwrap() = at(Vec3::X);
    frame(&mut world);
    assert_eq!(instance_override_slot(table(&world).record(slot).flags), 13);

    // Crossfade secondary slot receives the same override slot and updates with it.
    let crossfade_slot = world
        .resource_mut::<InstanceTable>()
        .set_crossfade(entity, 0.4)
        .unwrap();
    assert_eq!(instance_override_slot(table(&world).record(crossfade_slot).flags), 13);
    world.resource_mut::<InstanceTable>().set_override_slot(entity, 21);
    assert_eq!(instance_override_slot(table(&world).record(slot).flags), 21);
    assert_eq!(instance_override_slot(table(&world).record(crossfade_slot).flags), 21);

    // Switching to a billboard preserves both the billboard bit and override slot.
    world.remove_component::<MeshRenderer>(entity);
    world.insert(entity, BillboardRenderer::default());
    frame(&mut world);
    let flags = table(&world).record(slot).flags;
    assert_eq!(instance_low_flags(flags), INSTANCE_FLAG_BILLBOARD);
    assert_eq!(instance_override_slot(flags), 21);

    // Clearing removes the slot from the record.
    world.resource_mut::<InstanceTable>().set_override_slot(entity, 0);
    let flags = table(&world).record(slot).flags;
    assert_eq!(instance_low_flags(flags), INSTANCE_FLAG_BILLBOARD);
    assert_eq!(instance_override_slot(flags), 0);

    // Setting an override slot before the entity has a live record applies once synced.
    let late = world.spawn();
    world.resource_mut::<InstanceTable>().set_override_slot(late, 7);
    world.insert(late, MeshRenderer::default());
    world.insert(late, at(Vec3::Y));
    frame(&mut world);
    let late_slot = table(&world).slot_of(late).unwrap();
    assert_eq!(instance_override_slot(table(&world).record(late_slot).flags), 7);
}

#[test]
fn static_ranges_coalesce_adjacent_frees_across_repeated_resizes() {
    let mut table = InstanceTable::new();
    let mut first = table.allocate_range(10);
    let pin = table.allocate_range(4);
    let second = table.allocate_range(10);
    assert_eq!(pin, InstanceRange { first: 10, count: 4 });
    assert_eq!(second, InstanceRange { first: 14, count: 10 });
    assert_eq!(table.len(), 24);

    // Alternating 10 / 5 / 10 / 5 with a live range pinned after it must
    // reuse [0..10) every round instead of leaking fragments and growing.
    for round in 0..20 {
        table.free_range(first);
        first = table.allocate_range(5);
        assert_eq!(
            first,
            InstanceRange { first: 0, count: 5 },
            "round {round} shrink must reuse [0..5)"
        );
        table.free_range(first);
        first = table.allocate_range(10);
        assert_eq!(
            first,
            InstanceRange { first: 0, count: 10 },
            "round {round} regrow must coalesce [0..5)+[5..10) back to [0..10)"
        );
        assert_eq!(table.len(), 24, "table must stay bounded at round {round}");
    }

    // Three-way merge when freeing out of order (left, right, then middle).
    table.free_range(first);
    let a = table.allocate_range(3);
    let b = table.allocate_range(4);
    let c = table.allocate_range(3);
    table.free_range(a);
    table.free_range(c);
    table.free_range(b);
    assert_eq!(table.allocate_range(10), InstanceRange { first: 0, count: 10 });
    assert_eq!(table.len(), 24);

    // Growing 1, 2, ..., 16 across repeated rounds with a pinned range stays bounded.
    let mut dynamic = table.allocate_range(1);
    for _round in 0..20 {
        for count in 1..=16u32 {
            table.free_range(dynamic);
            dynamic = table.allocate_range(count);
        }
    }
    assert!(
        table.len() <= 24 + 32,
        "repeated 1..=16 resizes leaked slots: table len = {}",
        table.len()
    );
}

#[test]
fn upload_plan_respects_128_mib_binding_limit_past_524288_slots() {
    use super::{GpuInitPlan, INSTANCE_DATA_SIZE, TableUploadPlan, plan_gpu_init, plan_table_upload};
    use acacia_gpu::GpuBindGroupLayoutId;

    let limit_bytes: u64 = 128 << 20;
    let max_slots = InstanceTable::max_slots_for_limits(limit_bytes, 256 << 20);
    assert_eq!(max_slots, (limit_bytes / INSTANCE_DATA_SIZE) as u32);

    let plan = plan_table_upload(524_288, 600_000, max_slots, || unreachable!("must grow"));
    match plan {
        TableUploadPlan::Grow {
            new_capacity,
            record_count,
        } => {
            assert_eq!(record_count, 600_000);
            assert_eq!(new_capacity, max_slots);
            assert!(
                u64::from(new_capacity) * INSTANCE_DATA_SIZE <= limit_bytes,
                "planned buffer {} bytes ({} slots) exceeds 128 MiB storage binding limit",
                u64::from(new_capacity) * INSTANCE_DATA_SIZE,
                new_capacity
            );
        }
        other => panic!("expected Grow plan, got {other:?}"),
    }

    // Small device limit clamps both initial creation and growth without exceeding max_slots.
    let layout = GpuBindGroupLayoutId::from_parts(1, 1).unwrap();
    assert_eq!(
        plan_gpu_init(None, layout, 20, 100),
        GpuInitPlan::Create { capacity: 100 }
    );
    assert_eq!(
        plan_table_upload(64, 90, 100, || unreachable!("must grow")),
        TableUploadPlan::Grow {
            new_capacity: 100,
            record_count: 90,
        }
    );
    // Requests past max_slots are refused cleanly by try_allocate_range without growing records.
    let mut table = InstanceTable::new();
    table.set_max_slots(100);
    let r60 = table.try_allocate_range(60).unwrap();
    assert_eq!(r60, InstanceRange { first: 0, count: 60 });
    assert_eq!(table.try_allocate_range(50), None);
    assert_eq!(table.len(), 60);
    // Freeing a tail range and growing to 80 extends the tail rather than failing at 60 + 80 > 100.
    table.free_range(r60);
    let r80 = table.try_allocate_range(80).unwrap();
    assert_eq!(r80, InstanceRange { first: 0, count: 80 });
    assert_eq!(table.len(), 80);
    assert_eq!(
        table.try_allocate_range(20),
        Some(InstanceRange { first: 80, count: 20 })
    );
    assert_eq!(table.len(), 100);
}
