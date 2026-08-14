use std::collections::HashMap;

use acacia_core::{ArchetypeId, ComponentTypeId, Entity};

use super::{ArchetypeTable, Archetypes};
use crate::change_detection::RowChange;
use crate::column::{ColumnRegistration, TypedColumn};

fn test_info<T: Send + Sync + 'static>(
    _name: &'static str,
) -> (ComponentTypeId, ColumnRegistration) {
    (ComponentTypeId::of::<T>(), ColumnRegistration::typed::<T>())
}

fn unchanged(ids: &[ComponentTypeId]) -> Vec<(ComponentTypeId, RowChange)> {
    ids.iter()
        .copied()
        .map(|id| (id, RowChange::default()))
        .collect()
}

// --- empty_archetype_is_valid ---

#[test]
fn empty_archetype_is_valid() {
    let archetypes = Archetypes::new();
    let empty = archetypes.get(ArchetypeId::EMPTY);

    assert_eq!(empty.id(), ArchetypeId::EMPTY);
    assert_eq!(empty.component_types(), &[]);
    assert_eq!(empty.len(), 0);
    assert!(empty.is_empty());
}

// --- push_and_read_row ---

#[test]
fn push_and_read_row() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");
    let registrations = HashMap::from([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);
    assert!(table
        .get_column(u32_tid)
        .expect("u32 column must exist")
        .as_any()
        .is::<TypedColumn<u32>>());

    let entity = Entity::new(0, 1);
    let u32_val: u32 = 42;
    let f32_val: f32 = 2.72;

    let row = unsafe {
        table.push_row(
            entity,
            &[
                (u32_tid, &u32_val as *const u32 as *const u8),
                (f32_tid, &f32_val as *const f32 as *const u8),
            ],
            &unchanged(&[u32_tid, f32_tid]),
        )
    };

    assert_eq!(row, 0);
    assert_eq!(table.len(), 1);
    assert_eq!(table.entity_at(0), entity);

    let got_u32 = table.typed_slice::<u32>().expect("u32 column missing")[0];
    let got_f32 = table.typed_slice::<f32>().expect("f32 column missing")[0];

    assert_eq!(got_u32, 42);
    assert!((got_f32 - 2.72f32).abs() < f32::EPSILON);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn second_exclusive_column_borrow_panics() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = HashMap::from([(u32_tid, u32_info)]);
    let table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let _first = table
        .borrow_typed_slice_mut::<u32>()
        .expect("u32 column missing");
    let _second = table
        .borrow_typed_slice_mut::<u32>()
        .expect("u32 column missing");
}

// --- swap_remove_preserves_data ---

#[test]
fn swap_remove_preserves_data() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = HashMap::from([(u32_tid, u32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let e0 = Entity::new(0, 1);
    let e1 = Entity::new(1, 1);
    let e2 = Entity::new(2, 1);

    let vals: [(Entity, u32); 3] = [(e0, 10), (e1, 20), (e2, 30)];
    for (entity, val) in &vals {
        unsafe {
            table.push_row(
                *entity,
                &[(u32_tid, val as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }
    }

    // Remove middle row (index 1, entity e1, value 20).
    // e2 (value 30) should be swapped into index 1.
    let swapped = table.swap_remove_row(1);
    assert_eq!(swapped, Some(e2), "e2 should have been swapped into slot 1");

    assert_eq!(table.len(), 2);
    assert_eq!(table.entity_at(0), e0);
    assert_eq!(table.entity_at(1), e2);

    let column = table.typed_slice::<u32>().expect("column missing");
    let v0 = column[0];
    let v1 = column[1];
    assert_eq!(v0, 10);
    assert_eq!(v1, 30);
}

// --- swap_remove_last_no_swap ---

#[test]
fn swap_remove_last_no_swap() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = HashMap::from([(u32_tid, u32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let e0 = Entity::new(0, 1);
    let e1 = Entity::new(1, 1);

    let v0: u32 = 1;
    let v1: u32 = 2;

    unsafe {
        table.push_row(
            e0,
            &[(u32_tid, &v0 as *const u32 as *const u8)],
            &unchanged(&[u32_tid]),
        );
        table.push_row(
            e1,
            &[(u32_tid, &v1 as *const u32 as *const u8)],
            &unchanged(&[u32_tid]),
        );
    }

    // Remove the last row (index 1); no entity should be swapped.
    let swapped = table.swap_remove_row(1);
    assert_eq!(swapped, None);
    assert_eq!(table.len(), 1);
    assert_eq!(table.entity_at(0), e0);
}

// --- all_columns_same_length ---

#[test]
fn all_columns_same_length() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");
    let registrations = HashMap::from([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);

    for i in 0..5u32 {
        let entity = Entity::new(i, 1);
        let f = i as f32;
        unsafe {
            table.push_row(
                entity,
                &[
                    (u32_tid, &i as *const u32 as *const u8),
                    (f32_tid, &f as *const f32 as *const u8),
                ],
                &unchanged(&[u32_tid, f32_tid]),
            );
        }
    }

    let n = table.len();
    assert_eq!(n, 5);
    assert_eq!(table.get_column(u32_tid).unwrap().len(), n);
    assert_eq!(table.get_column(f32_tid).unwrap().len(), n);
}

#[test]
fn direct_transfer_allocates_no_retained_staging_buffers() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");
    let mut archetypes = Archetypes::new();
    archetypes.register_column(u32_tid, u32_info);
    archetypes.register_column(f32_tid, f32_info);
    let source = archetypes.get_or_insert(&[u32_tid, f32_tid]);
    let target = archetypes.get_or_insert(&[u32_tid]);

    for index in 0..3u32 {
        unsafe {
            archetypes.push_row(
                target,
                Entity::new(index, 1),
                &[(u32_tid, &index as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }
    }
    let retained = 99u32;
    let removed = 1.5f32;
    let entity = Entity::new(99, 1);
    unsafe {
        archetypes.push_row(
            source,
            entity,
            &[
                (u32_tid, &retained as *const u32 as *const u8),
                (f32_tid, &removed as *const f32 as *const u8),
            ],
            &unchanged(&[u32_tid, f32_tid]),
        );
    }

    let ((new_row, swapped), allocations) = crate::test_alloc::allocations_during(|| unsafe {
        archetypes.transfer_row(source, 0, target, entity, &[], None)
    });

    assert_eq!(allocations, 0);
    assert_eq!(swapped, None);
    assert_eq!(new_row, 3);
    assert!(archetypes.get(source).is_empty());
    assert_eq!(archetypes.get(target).entity_at(new_row), entity);
    let retained = archetypes
        .get(target)
        .typed_slice::<u32>()
        .expect("retained column");
    assert_eq!(retained[new_row], 99);
}

#[test]
fn repeated_typed_registration_allocates_nothing() {
    let type_id = ComponentTypeId::of::<u32>();
    let mut archetypes = Archetypes::new();
    archetypes.register_column(type_id, ColumnRegistration::typed::<u32>());

    let (_, allocations) = crate::test_alloc::allocations_during(|| {
        for _ in 0..10_000 {
            archetypes.register_column(type_id, ColumnRegistration::typed::<u32>());
        }
    });

    assert_eq!(allocations, 0);
}

#[test]
fn change_trackers_follow_live_rows_after_high_water_churn() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = HashMap::from([(u32_tid, u32_info)]);
    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    for index in 0..1024u32 {
        let value = index;
        unsafe {
            table.push_row(
                Entity::new(index, 1),
                &[(u32_tid, &value as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }
    }
    assert_eq!(table.change_tracker_len(u32_tid), Some(1024));

    while !table.is_empty() {
        table.swap_remove_row(0);
    }
    assert_eq!(table.change_tracker_len(u32_tid), Some(0));

    let value = 7u32;
    unsafe {
        table.push_row(
            Entity::new(2048, 1),
            &[(u32_tid, &value as *const u32 as *const u8)],
            &unchanged(&[u32_tid]),
        );
    }
    assert_eq!(table.change_tracker_len(u32_tid), Some(1));
}

// --- archetype_identity_order_independent ---

#[test]
fn archetype_identity_order_independent() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");

    let mut archetypes = Archetypes::new();
    archetypes.register_column(u32_tid, u32_info);
    archetypes.register_column(f32_tid, f32_info);

    let id_a = archetypes.get_or_insert(&[u32_tid, f32_tid]);
    let id_b = archetypes.get_or_insert(&[f32_tid, u32_tid]);

    assert_eq!(
        id_a, id_b,
        "same component set must yield the same archetype id regardless of input order"
    );
    // Only one new archetype should have been created (plus the empty one).
    assert_eq!(archetypes.len(), 2);
}

// --- graph_edge_caching ---

#[test]
fn graph_edge_caching() {
    let (u32_tid, _) = test_info::<u32>("u32");

    let mut archetypes = Archetypes::new();
    let target = ArchetypeId(1);

    archetypes.cache_add_edge(ArchetypeId::EMPTY, u32_tid, target);

    assert_eq!(
        archetypes.find_add_target(ArchetypeId::EMPTY, u32_tid),
        Some(target),
    );
    assert_eq!(
        archetypes.find_remove_target(ArchetypeId::EMPTY, u32_tid),
        None,
        "add edge must not appear as remove edge",
    );
}

// --- get_or_insert_creates_once ---

#[test]
fn get_or_insert_creates_once() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");

    let mut archetypes = Archetypes::new();
    archetypes.register_column(u32_tid, u32_info);

    let id1 = archetypes.get_or_insert(&[u32_tid]);
    let id2 = archetypes.get_or_insert(&[u32_tid]);

    assert_eq!(id1, id2);
    // Empty archetype + one new archetype = 2 total.
    assert_eq!(archetypes.len(), 2);
}

// --- push_row_wrong_component_count (panic test) ---

#[test]
#[should_panic]
fn push_row_wrong_component_count() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");
    let registrations = HashMap::from([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);

    let entity = Entity::new(0, 1);
    let u32_val: u32 = 99;

    unsafe {
        table.push_row(
            entity,
            &[(u32_tid, &u32_val as *const u32 as *const u8)],
            &unchanged(&[u32_tid]),
        );
    }
}
