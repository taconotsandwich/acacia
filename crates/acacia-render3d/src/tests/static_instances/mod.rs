use acacia_core::engine::EntityBits;
use acacia_core::{Aabb3D, AssetId, Entity, Vector3};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use bytemuck::Zeroable;
use glam::Vec3;

use crate::components::MaterialId;
use crate::instance_buffer::InstanceData;
use crate::instance_table::InstanceTable;
use crate::static_instances::{InstanceRange, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner};

fn instances(count: usize) -> Vec<InstanceData> {
    (0..count)
        .map(|index| {
            let mut instance = InstanceData::zeroed();
            instance.model_matrix = glam::Mat4::from_translation(glam::Vec3::X * index as f32).to_cols_array_2d();
            instance
        })
        .collect()
}

fn batch(first: u32, count: u32) -> StaticInstanceBatch {
    StaticInstanceBatch {
        mesh: Handle::<Mesh>::new(AssetId::new()),
        runtime_mesh: None,
        material: MaterialId(AssetId::new()),
        range: InstanceRange { first, count },
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::ONE),
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_layer: Default::default(),
        sort_order: Default::default(),
        moving: false,
    }
}

fn owner(key: u64) -> StaticInstanceOwner {
    StaticInstanceOwner {
        entity: Entity::new(4, 1),
        key,
    }
}

#[test]
fn insert_queues_one_upload_and_replace_queues_another() {
    let mut batches = StaticInstanceBatches::new();

    batches.insert(owner(0), instances(3), vec![batch(0, 3)]);
    assert_eq!(batches.pending_upload_count(), 1);
    assert_eq!(batches.draws().count(), 0, "nothing draws before its upload");

    let uploaded = batches.take_pending();
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].0, owner(0));
    assert_eq!(uploaded[0].1.len(), 3);
    assert_eq!(batches.pending_upload_count(), 0);
    assert!(batches.take_pending().is_empty(), "one insert is one upload");

    // Two replacements before the next upload send only the latest instances.
    batches.insert(owner(0), instances(1), vec![batch(0, 1)]);
    batches.insert(owner(0), instances(2), vec![batch(0, 1), batch(1, 1)]);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches.pending_upload_count(), 1);

    let uploaded = batches.take_pending();
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].1.len(), 2);
    assert_eq!(uploaded[0].1[1].model_matrix[3][0], 1.0);
}

#[test]
fn remove_frees_the_owner_entry() {
    let mut batches = StaticInstanceBatches::new();
    batches.insert(owner(0), instances(2), vec![batch(0, 2)]);
    batches.insert(owner(1), instances(1), vec![batch(0, 1)]);

    assert!(batches.remove(owner(0)));

    assert!(!batches.contains(owner(0)));
    assert!(batches.contains(owner(1)));
    assert_eq!(batches.len(), 1);
    assert_eq!(batches.pending_upload_count(), 1);
    let uploaded = batches.take_pending();
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].0, owner(1));
    assert!(!batches.remove(owner(0)), "a removed owner has no entry left");
}

#[test]
fn upload_writes_each_owner_into_a_table_range_with_its_layers() {
    let mut table = InstanceTable::new();
    let mut batches = StaticInstanceBatches::new();
    batches.insert(owner(0), instances(3), vec![batch(1, 2)]);
    batches.insert(owner(1), instances(2), vec![batch(0, 2)]);

    assert_eq!(batches.upload(&mut table, |_| 0b1000), 2);
    assert_eq!(batches.pending_upload_count(), 0);
    let draws: Vec<_> = batches.draws().map(|draw| draw.instances()).collect();
    assert_eq!(
        draws,
        [
            InstanceRange { first: 1, count: 2 },
            InstanceRange { first: 3, count: 2 },
        ]
    );
    assert_eq!(table.record(2).model_matrix[3][0], 2.0);
    assert!(table.records().iter().all(|record| record.layer_mask == 0b1000));

    let same_size = table.len();
    batches.insert(owner(1), instances(2), vec![batch(0, 2)]);
    batches.upload(&mut table, |_| 0b1000);
    assert_eq!(table.len(), same_size, "a same-sized replacement keeps its range");

    assert!(batches.remove(owner(0)));
    batches.upload(&mut table, |_| 0b1000);
    assert!(
        table.records()[..3].iter().all(|record| record.layer_mask == 0),
        "a removed owner's slots are cleared"
    );
    batches.insert(owner(2), instances(3), vec![batch(0, 3)]);
    batches.upload(&mut table, |_| 1);
    assert_eq!(table.len(), same_size, "freed ranges are reused");
}

#[test]
fn stamping_layers_rewrites_only_the_entity_ranges() {
    let mut table = InstanceTable::new();
    let mut batches = StaticInstanceBatches::new();
    let other = StaticInstanceOwner {
        entity: Entity::new(9, 1),
        key: 0,
    };
    batches.insert(owner(0), instances(1), vec![batch(0, 1)]);
    batches.insert(owner(1), instances(1), vec![batch(0, 1)]);
    batches.insert(other, instances(1), vec![batch(0, 1)]);
    batches.upload(&mut table, |_| 1);

    batches.stamp_layers(owner(0).entity, 0b110, &mut table);
    let masks: Vec<_> = table.records().iter().map(|record| record.layer_mask).collect();
    assert_eq!(masks, [0b110, 0b110, 1]);
}

#[test]
#[should_panic(expected = "reaches past 2 instances")]
fn insert_rejects_a_batch_range_past_its_instances() {
    let mut batches = StaticInstanceBatches::new();
    batches.insert(owner(0), instances(2), vec![batch(1, 2)]);
}

#[test]
#[should_panic(expected = "static instance range overflows")]
fn insert_rejects_an_overflowing_instance_range() {
    let mut batches = StaticInstanceBatches::new();
    batches.insert(owner(0), instances(2), vec![batch(u32::MAX, 2)]);
}

#[test]
fn baked_row_changes_and_evictions_replace_static_metadata_in_the_current_upload() {
    let mut batches = StaticInstanceBatches::new();
    let mut records = instances(1);
    records[0].entity_index = 7;
    let mut geometry = acacia_mesh::cube_mesh();
    let uvs = acacia_mesh::engine::uvs(&geometry).to_vec();
    let count = geometry.vertex_count();
    *acacia_mesh::engine::uv_sets_mut(&mut geometry) = vec![uvs, vec![[0.25, 0.75]; count]];
    let draw = batch(0, 1);
    acacia_loader::engine::handle_set_loading(&draw.mesh);
    acacia_loader::engine::handle_set_loaded(&draw.mesh, geometry);
    batches.insert(owner(0), records, vec![draw]);
    batches.take_pending();
    let rows = [(7, u32::MAX)].into_iter().collect();
    batches.set_gi_indices(&rows);
    let uploaded = batches.take_pending();
    assert_eq!(uploaded[0].1[0].gi_index, u32::MAX);
    batches.set_gi_indices(&rows);
    assert_eq!(
        batches.pending_upload_count(),
        0,
        "stable rows keep the resident static buffer"
    );
    batches.set_gi_indices(&std::collections::HashMap::new());
    let uploaded = batches.take_pending();
    assert_eq!(
        uploaded[0].1[0].gi_index, 0,
        "eviction clears the prior atlas row before this upload"
    );
}

#[test]
fn replacement_with_different_instance_count_moves_to_new_range_and_system_uploads() {
    use acacia_ecs::World;

    let mut world = World::new();
    let entity = world.spawn();
    let key = StaticInstanceOwner { entity, key: 1 };
    let mut batches = StaticInstanceBatches::new();
    batches.insert(key, instances(2), vec![batch(0, 2)]);
    world.insert_resource(batches);
    world.insert_resource(InstanceTable::new());

    crate::static_instances::upload_static_instance_batches_system(&mut world);
    {
        let batches = world.resource::<StaticInstanceBatches>();
        let table = world.resource::<InstanceTable>();
        assert_eq!(batches.pending_upload_count(), 0);
        assert_eq!(
            batches.draws().next().unwrap().instances(),
            InstanceRange { first: 0, count: 2 }
        );
        assert_eq!(table.len(), 2);
    }

    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(key, instances(2), vec![batch(0, 2)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);
    {
        let batches = world.resource::<StaticInstanceBatches>();
        assert_eq!(
            batches.draws().next().unwrap().instances(),
            InstanceRange { first: 0, count: 2 }
        );
    }

    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(key, instances(4), vec![batch(0, 4)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);
    {
        let batches = world.resource::<StaticInstanceBatches>();
        let table = world.resource::<InstanceTable>();
        assert_eq!(
            batches.draws().next().unwrap().instances(),
            InstanceRange { first: 0, count: 4 }
        );
        assert_eq!(table.len(), 4);
    }

    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(key, instances(1), vec![batch(0, 1)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);
    {
        let batches = world.resource::<StaticInstanceBatches>();
        let table = world.resource::<InstanceTable>();
        assert_eq!(
            batches.draws().next().unwrap().instances(),
            InstanceRange { first: 0, count: 1 }
        );
        assert!(table.records()[1..4].iter().all(|r| r.layer_mask == 0));
    }

    // When a live owner pins the slots after `key`, growing moves `key` past it and clears the old range.
    let pin = StaticInstanceOwner { entity, key: 2 };
    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(pin, instances(3), vec![batch(0, 3)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);
    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(key, instances(2), vec![batch(0, 2)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);
    let batches = world.resource::<StaticInstanceBatches>();
    let table = world.resource::<InstanceTable>();
    let key_range = batches.draws().find(|draw| draw.owner == key).unwrap().instances();
    assert_eq!(key_range, InstanceRange { first: 4, count: 2 });
    assert!(table.records()[..1].iter().all(|r| r.layer_mask == 0));
}

#[test]
fn replacement_with_same_instance_count_keeps_existing_range() {
    use acacia_ecs::World;

    let mut world = World::new();
    let entity = world.spawn();
    let spacer = StaticInstanceOwner { entity, key: 1 };
    let target = StaticInstanceOwner { entity, key: 2 };
    let mut batches = StaticInstanceBatches::new();
    batches.insert(spacer, instances(2), vec![batch(0, 2)]);
    batches.insert(target, instances(2), vec![batch(0, 2)]);
    world.insert_resource(batches);
    world.insert_resource(InstanceTable::new());

    crate::static_instances::upload_static_instance_batches_system(&mut world);
    world.resource_mut::<StaticInstanceBatches>().remove(spacer);
    crate::static_instances::upload_static_instance_batches_system(&mut world);

    let mut updated = instances(2);
    updated[0].model_matrix = glam::Mat4::from_translation(glam::Vec3::X * 9.0).to_cols_array_2d();
    world
        .resource_mut::<StaticInstanceBatches>()
        .insert(target, updated, vec![batch(0, 2)]);
    crate::static_instances::upload_static_instance_batches_system(&mut world);

    let batches = world.resource::<StaticInstanceBatches>();
    let table = world.resource::<InstanceTable>();
    assert_eq!(
        batches.draws().next().unwrap().instances(),
        InstanceRange { first: 2, count: 2 }
    );
    assert_eq!(table.record(2).model_matrix[3][0], 9.0);
}

#[test]
fn upload_populates_unset_static_instance_bounds_and_preserves_existing() {
    let mut table = InstanceTable::new();
    let mut batches = StaticInstanceBatches::new();

    let loaded_draw = batch(0, 2);
    let mut geometry = acacia_mesh::cube_mesh();
    acacia_mesh::engine::set_bounds(&mut geometry, Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0)));
    acacia_loader::engine::handle_set_loading(&loaded_draw.mesh);
    acacia_loader::engine::handle_set_loaded(&loaded_draw.mesh, geometry);

    let mut loaded_records = instances(2);
    loaded_records[0].model_matrix = glam::Mat4::from_scale_rotation_translation(
        Vec3::new(1.0, 2.0, 3.0),
        glam::Quat::IDENTITY,
        Vec3::new(4.0, 5.0, 6.0),
    )
    .to_cols_array_2d();
    loaded_records[1].bounds_center = [9.0, 8.0, 7.0];
    loaded_records[1].bounds_radius = 12.5;

    let unloaded_draw = StaticInstanceBatch {
        mesh: Handle::<Mesh>::new(AssetId::new()),
        runtime_mesh: None,
        material: MaterialId(AssetId::new()),
        range: InstanceRange { first: 0, count: 1 },
        bounds: Aabb3D::new(Vector3::new(1.0, 2.0, 3.0), Vector3::new(3.0, 4.0, 5.0)),
        shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
        sort_layer: Default::default(),
        sort_order: Default::default(),
        moving: false,
    };

    batches.insert(owner(0), loaded_records, vec![loaded_draw]);
    batches.insert(owner(1), instances(1), vec![unloaded_draw]);
    batches.upload(&mut table, |_| 1);

    let rec0 = table.record(0);
    assert_eq!(rec0.bounds_center, [4.0, 5.0, 6.0]);
    assert!((rec0.bounds_radius - Vec3::new(1.0, 2.0, 3.0).length()).abs() < 1e-5);
    assert_eq!(
        rec0.previous_model_matrix, rec0.model_matrix,
        "static instances with zeroed previous_model_matrix settle to model_matrix"
    );

    let rec1 = table.record(1);
    assert_eq!(rec1.bounds_center, [9.0, 8.0, 7.0]);
    assert_eq!(rec1.bounds_radius, 12.5);

    let rec2 = table.record(2);
    assert_eq!(rec2.bounds_center, [2.0, 3.0, 4.0]);
    assert!((rec2.bounds_radius - Vec3::splat(1.0).length()).abs() < 1e-5);
}

#[test]
fn batch_exceeding_device_slot_limit_is_skipped_with_one_error_while_others_draw() {
    use std::cell::RefCell;

    thread_local! {
        static ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    struct CaptureErrors;
    impl tracing::Subscriber for CaptureErrors {
        fn enabled(&self, meta: &tracing::Metadata<'_>) -> bool {
            *meta.level() == tracing::Level::ERROR
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            struct Fields(String);
            impl tracing::field::Visit for Fields {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    use std::fmt::Write;
                    let _ = write!(self.0, "{}={value:?} ", field.name());
                }
            }
            let mut fields = Fields(String::new());
            event.record(&mut fields);
            ERRORS.with_borrow_mut(|list| list.push(fields.0));
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    let mut table = InstanceTable::new();
    table.set_max_slots(10);
    let mut batches = StaticInstanceBatches::new();

    let small_owner = owner(1);
    let huge_owner = owner(2);
    batches.insert(small_owner, instances(4), vec![batch(0, 4)]);
    batches.insert(huge_owner, instances(12), vec![batch(0, 12)]);

    ERRORS.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(CaptureErrors, || {
        let uploaded = batches.upload(&mut table, |_| 1);
        assert_eq!(uploaded, 1, "only the batch that fits uploads");

        // Re-submitting the same overflowing count emits no second error.
        batches.insert(huge_owner, instances(12), vec![batch(0, 12)]);
        assert_eq!(batches.upload(&mut table, |_| 1), 0);
    });

    let error_events = ERRORS.with_borrow_mut(std::mem::take);
    assert_eq!(
        error_events.len(),
        1,
        "overflowing batch must log exactly one error, got {error_events:?}"
    );
    let text = &error_events[0];
    assert!(
        text.contains(&format!("{:?}", huge_owner.entity)),
        "error must name node entity: {text}"
    );
    assert!(text.contains("count=12"), "error must name requested count: {text}");
    assert!(text.contains("limit=10"), "error must name device limit: {text}");

    let drawn: Vec<_> = batches.draws().collect();
    assert_eq!(
        drawn.len(),
        1,
        "smaller batch keeps drawing while overflowing batch is skipped"
    );
    assert_eq!(drawn[0].owner, small_owner);
    assert_eq!(drawn[0].instances(), InstanceRange { first: 0, count: 4 });
    assert_eq!(table.len(), 4);

    // Shrinking the overflowing batch so it fits restores drawing cleanly.
    batches.insert(huge_owner, instances(6), vec![batch(0, 6)]);
    assert_eq!(batches.upload(&mut table, |_| 1), 1);
    assert_eq!(batches.draws().count(), 2);
    assert_eq!(table.len(), 10);

    // A third batch that overflows while slots are full draws automatically once space is freed.
    let third_owner = owner(3);
    batches.insert(third_owner, instances(4), vec![batch(0, 4)]);
    assert_eq!(batches.upload(&mut table, |_| 1), 0);
    assert_eq!(batches.draws().count(), 2);
    batches.remove(small_owner);
    assert_eq!(batches.upload(&mut table, |_| 1), 1);
    assert_eq!(batches.draws().count(), 2);
    assert!(batches.draws().any(|draw| draw.owner == third_owner));
}
