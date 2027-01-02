use acacia_core::engine::EntityBits;
use alloc::vec::Vec;
use core::alloc::Layout;

use acacia_core::{ArchetypeId, ComponentTypeId, DropFn, Entity};

use super::{ArchetypeTable, Archetypes};
use crate::change_detection::{ChangeClock, ChangeCursor, RowChange};
use crate::column::{ByteSource, ColumnRegistration, TypedColumn, TypedSource};
use crate::id_map::IdMap;

fn test_info<T: Send + Sync + 'static>(_name: &'static str) -> (ComponentTypeId, ColumnRegistration) {
    (ComponentTypeId::of::<T>(), ColumnRegistration::typed::<T>())
}

fn unchanged(ids: &[ComponentTypeId]) -> Vec<(ComponentTypeId, RowChange)> {
    ids.iter().copied().map(|id| (id, RowChange::default())).collect()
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
    let registrations = IdMap::from_iter([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);
    assert!(
        table
            .get_column(u32_tid)
            .expect("u32 column must exist")
            .as_any()
            .is::<TypedColumn<u32>>()
    );

    let entity = Entity::new(0, 1);
    let u32_val: u32 = 42;
    let f32_val: f32 = 2.72;

    let mut u32_source = TypedSource::new(u32_val);
    let mut f32_source = TypedSource::new(f32_val);
    let row = table.push_row(
        entity,
        &mut [&mut u32_source, &mut f32_source],
        &unchanged(&[u32_tid, f32_tid]),
    );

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
    let registrations = IdMap::from_iter([(u32_tid, u32_info)]);
    let table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let _first = table.borrow_typed_slice_mut::<u32>().expect("u32 column missing");
    let _second = table.borrow_typed_slice_mut::<u32>().expect("u32 column missing");
}

// --- swap_remove_preserves_data ---

#[test]
fn swap_remove_preserves_data() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = IdMap::from_iter([(u32_tid, u32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let e0 = Entity::new(0, 1);
    let e1 = Entity::new(1, 1);
    let e2 = Entity::new(2, 1);

    let vals: [(Entity, u32); 3] = [(e0, 10), (e1, 20), (e2, 30)];
    for (entity, val) in &vals {
        let mut source = TypedSource::new(*val);
        table.push_row(*entity, &mut [&mut source], &unchanged(&[u32_tid]));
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
    let registrations = IdMap::from_iter([(u32_tid, u32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    let e0 = Entity::new(0, 1);
    let e1 = Entity::new(1, 1);

    let v0: u32 = 1;
    let v1: u32 = 2;

    let mut source = TypedSource::new(v0);
    table.push_row(e0, &mut [&mut source], &unchanged(&[u32_tid]));
    let mut source = TypedSource::new(v1);
    table.push_row(e1, &mut [&mut source], &unchanged(&[u32_tid]));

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
    let registrations = IdMap::from_iter([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);

    for i in 0..5u32 {
        let entity = Entity::new(i, 1);
        let f = i as f32;
        let mut i = TypedSource::new(i);
        let mut f = TypedSource::new(f);
        table.push_row(entity, &mut [&mut i, &mut f], &unchanged(&[u32_tid, f32_tid]));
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
        let mut source = TypedSource::new(index);
        archetypes.push_row(
            target,
            Entity::new(index, 1),
            &mut [&mut source],
            &unchanged(&[u32_tid]),
        );
    }
    let retained = 99u32;
    let removed = 1.5f32;
    let entity = Entity::new(99, 1);
    let mut retained = TypedSource::new(retained);
    let mut removed = TypedSource::new(removed);
    archetypes.push_row(
        source,
        entity,
        &mut [&mut retained, &mut removed],
        &unchanged(&[u32_tid, f32_tid]),
    );

    let mut removed = smallvec::SmallVec::new();
    let ((new_row, swapped), allocations) = acacia_benchmark_support::allocations_during(|| {
        archetypes.transfer_row((source, 0), target, entity, &mut [], None, &mut removed)
    });

    assert_eq!(allocations, 0);
    assert_eq!(swapped, None);
    assert_eq!(new_row, 3);
    assert!(removed.is_empty());
    assert!(archetypes.get(source).is_empty());
    assert_eq!(archetypes.get(target).entity_at(new_row), entity);
    let retained = archetypes.get(target).typed_slice::<u32>().expect("retained column");
    assert_eq!(retained[new_row], 99);
}

#[test]
fn transfer_keeps_shared_columns_between_dropped_and_added_ones() {
    let mut archetypes = Archetypes::new();
    let mut ids = [
        ComponentTypeId::of::<u8>(),
        ComponentTypeId::of::<u16>(),
        ComponentTypeId::of::<u32>(),
        ComponentTypeId::of::<u64>(),
        ComponentTypeId::of::<i32>(),
        ComponentTypeId::of::<i64>(),
    ];
    ids.sort_unstable();
    for id in ids {
        archetypes.register_column(
            id,
            ColumnRegistration::raw(
                id,
                Layout::new::<u32>(),
                Some(DropFn::new(Layout::new::<u32>(), |_| {})),
                None,
            ),
        );
    }
    // In id order: dropped, added, shared, dropped, shared, added.
    let source = archetypes.get_or_insert(&[ids[0], ids[2], ids[3], ids[4]]);
    let target = archetypes.get_or_insert(&[ids[1], ids[2], ids[4], ids[5]]);
    let stamped = |id: ComponentTypeId, clock: &ChangeClock| {
        let added = clock.next();
        (
            id,
            RowChange {
                added,
                changed: clock.next(),
            },
        )
    };
    let clock = ChangeClock::from_cursor(ChangeCursor::START);
    let row = |archetypes: &mut Archetypes, index: u32| {
        let values = [0, 2, 3, 4].map(|id: u32| (index * 10 + id).to_le_bytes());
        let mut sources = [0, 2, 3, 4].map(|id| ids[id]).into_iter().zip(&values);
        let [mut a, mut b, mut c, mut d] = core::array::from_fn(|_| {
            let (id, bytes) = sources.next().expect("one value per column");
            ByteSource::new(id, bytes)
        });
        let changes = [0, 2, 3, 4].map(|id| stamped(ids[id], &clock));
        archetypes.push_row(
            source,
            Entity::new(index, 1),
            &mut [&mut a, &mut b, &mut c, &mut d],
            &changes,
        );
        changes
    };
    let moved = row(&mut archetypes, 0);
    let stays = row(&mut archetypes, 1);

    let (first, last) = (91u32.to_le_bytes(), 95u32.to_le_bytes());
    let mut first = ByteSource::new(ids[1], &first);
    let mut last = ByteSource::new(ids[5], &last);
    let added = clock.next();
    let mut removed = smallvec::SmallVec::new();
    let (new_row, swapped) = archetypes.transfer_row(
        (source, 0),
        target,
        Entity::new(0, 1),
        &mut [&mut last, &mut first],
        Some(added),
        &mut removed,
    );

    assert_eq!((new_row, swapped), (0, Some(Entity::new(1, 1))));
    assert_eq!(removed.len(), 2);
    let read = |table: &ArchetypeTable, id| {
        let bytes = table.byte_slice_by_id(id, 0).expect("the table has the column");
        u32::from_le_bytes(bytes[..].try_into().expect("four bytes"))
    };
    let table = archetypes.get(target);
    assert_eq!([1, 2, 4, 5].map(|id| read(table, ids[id])), [91, 2, 4, 95]);
    assert_eq!(table.row_change(ids[2], 0), Some(moved[1].1));
    assert_eq!(table.row_change(ids[4], 0), Some(moved[3].1));
    for id in [ids[1], ids[5]] {
        assert_eq!(
            table.row_change(id, 0),
            Some(RowChange {
                added,
                changed: ChangeCursor::START
            })
        );
    }
    let table = archetypes.get(source);
    assert_eq!(table.len(), 1);
    for ((index, id), (_, change)) in [0, 2, 3, 4].into_iter().enumerate().zip(stays) {
        assert_eq!(read(table, ids[id]), 10 + id as u32, "column {index}");
        assert_eq!(table.row_change(ids[id], 0), Some(change));
        assert_eq!(table.change_tracker_len(ids[id]), Some(1));
    }
}

#[test]
fn repeated_typed_registration_allocates_nothing() {
    let type_id = ComponentTypeId::of::<u32>();
    let mut archetypes = Archetypes::new();
    archetypes.register_column(type_id, ColumnRegistration::typed::<u32>());

    let (_, allocations) = acacia_benchmark_support::allocations_during(|| {
        for _ in 0..10_000 {
            archetypes.register_column(type_id, ColumnRegistration::typed::<u32>());
        }
    });

    assert_eq!(allocations, 0);
}

#[test]
fn change_trackers_follow_live_rows_after_high_water_churn() {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let registrations = IdMap::from_iter([(u32_tid, u32_info)]);
    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid], &registrations);

    for index in 0..1024u32 {
        let value = index;
        let mut source = TypedSource::new(value);
        table.push_row(Entity::new(index, 1), &mut [&mut source], &unchanged(&[u32_tid]));
    }
    assert_eq!(table.change_tracker_len(u32_tid), Some(1024));

    while !table.is_empty() {
        table.swap_remove_row(0);
    }
    assert_eq!(table.change_tracker_len(u32_tid), Some(0));

    let value = 7u32;
    let mut source = TypedSource::new(value);
    table.push_row(Entity::new(2048, 1), &mut [&mut source], &unchanged(&[u32_tid]));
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

    assert_eq!(archetypes.find_add_target(ArchetypeId::EMPTY, u32_tid), Some(target),);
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
    let registrations = IdMap::from_iter([(u32_tid, u32_info), (f32_tid, f32_info)]);

    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);

    let entity = Entity::new(0, 1);
    let u32_val: u32 = 99;

    let mut source = TypedSource::new(u32_val);
    table.push_row(entity, &mut [&mut source], &unchanged(&[u32_tid]));
}

// --- scoped column slots ---

fn u32_f32_table(rows: &[(u32, f32)]) -> (ComponentTypeId, ComponentTypeId, ArchetypeTable) {
    let (u32_tid, u32_info) = test_info::<u32>("u32");
    let (f32_tid, f32_info) = test_info::<f32>("f32");
    let registrations = IdMap::from_iter([(u32_tid, u32_info), (f32_tid, f32_info)]);
    let mut table = ArchetypeTable::new(ArchetypeId(1), &[u32_tid, f32_tid], &registrations);
    for (index, (int, float)) in rows.iter().copied().enumerate() {
        let mut int = TypedSource::new(int);
        let mut float = TypedSource::new(float);
        table.push_row(
            Entity::new(index as u32, 1),
            &mut [&mut int, &mut float],
            &unchanged(&[u32_tid, f32_tid]),
        );
    }
    (u32_tid, f32_tid, table)
}

#[test]
fn scoped_slot_projects_typed_row_and_returns_closure_result() {
    let (u32_tid, _, table) = u32_f32_table(&[(10, 0.5), (20, 1.5)]);

    let doubled = table.with_column_slot_mut(u32_tid, 1, |mut slot| {
        assert!(slot.bytes_mut().is_none(), "typed rows never project as bytes");
        let value = slot.typed_mut::<u32>().expect("u32 row");
        *value *= 2;
        *value
    });

    assert_eq!(doubled, Some(40));
    assert_eq!(table.typed_slice::<u32>().expect("u32 column")[1], 40);
}

#[test]
fn scoped_slot_address_matches_the_row_address() {
    let (u32_tid, _, table) = u32_f32_table(&[(10, 0.5), (20, 1.5)]);

    let shared_path = table.get_owned_column(u32_tid).expect("u32 column").ptr_at(1);
    let scoped = table
        .with_column_slot_mut(u32_tid, 1, |mut slot| slot.as_mut_ptr())
        .expect("u32 column");

    assert_eq!(scoped.cast_const(), shared_path);
}

#[test]
fn scoped_slot_projects_byte_rows() {
    let type_id = ComponentTypeId::next_dynamic();
    let registrations = IdMap::from_iter([(
        type_id,
        ColumnRegistration::raw(type_id, Layout::new::<u32>(), None, None),
    )]);
    let mut table = ArchetypeTable::new(ArchetypeId(1), &[type_id], &registrations);
    let bytes = 7u32.to_ne_bytes();
    let mut source = ByteSource::new(type_id, &bytes);
    table.push_row(Entity::new(0, 1), &mut [&mut source], &unchanged(&[type_id]));

    let previous = table.with_column_slot_mut(type_id, 0, |mut slot| {
        assert!(
            slot.typed_mut::<u32>().is_none(),
            "byte rows never project as a typed value"
        );
        let row = slot.bytes_mut().expect("byte row");
        let previous = u32::from_ne_bytes(row[..4].try_into().expect("u32 row"));
        row.copy_from_slice(&9u32.to_ne_bytes());
        previous
    });

    assert_eq!(previous, Some(7));
    let row = table.byte_slice_by_id(type_id, 0).expect("byte row");
    assert_eq!(u32::from_ne_bytes(row[..4].try_into().expect("u32 row")), 9);
}

#[test]
fn scoped_slot_missing_column_is_none() {
    let (_, _, table) = u32_f32_table(&[(10, 0.5)]);

    let result: Option<()> = table.with_column_slot_mut(ComponentTypeId::of::<u64>(), 0, |_slot| {
        unreachable!("the closure must not run without a column")
    });

    assert_eq!(result, None);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn nested_exclusive_borrow_inside_scoped_slot_panics() {
    let (u32_tid, _, table) = u32_f32_table(&[(10, 0.5)]);

    table.with_column_slot_mut(u32_tid, 0, |_slot| {
        let _ = table.get_owned_column_mut(u32_tid);
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already exclusively borrowed")]
fn nested_shared_borrow_inside_scoped_slot_panics() {
    let (u32_tid, _, table) = u32_f32_table(&[(10, 0.5)]);

    table.with_column_slot_mut(u32_tid, 0, |_slot| {
        drop(table.typed_slice::<u32>());
    });
}

#[test]
fn disjoint_column_borrows_inside_scoped_slot() {
    let (u32_tid, f32_tid, table) = u32_f32_table(&[(10, 0.5)]);

    let result = table.with_column_slot_mut(u32_tid, 0, |mut slot| {
        let int = slot.typed_mut::<u32>().expect("u32 row");
        *int += 1;
        {
            let mut floats = table.borrow_typed_slice_mut::<f32>().expect("f32 column");
            floats[0] += 1.0;
        }
        let float = table
            .with_column_slot_mut(f32_tid, 0, |mut slot| {
                let float = slot.typed_mut::<f32>().expect("f32 row");
                *float += 1.0;
                *float
            })
            .expect("f32 column");
        (*int, float)
    });

    assert_eq!(result, Some((11, 2.5)));
    assert_eq!(table.typed_slice::<u32>().expect("u32 column")[0], 11);
    assert_eq!(table.typed_slice::<f32>().expect("f32 column")[0], 2.5);
}

#[test]
#[should_panic(expected = "column index 1 out of bounds")]
fn scoped_slot_out_of_bounds_row_panics() {
    let (u32_tid, _, table) = u32_f32_table(&[(10, 0.5)]);

    table.with_column_slot_mut(u32_tid, 1, |_slot| ());
}

// --- scoped column sets ---

#[test]
fn column_set_holds_a_write_beside_a_read_and_matches_the_pointer_path() {
    let (u32_tid, f32_tid, table) = u32_f32_table(&[(10, 0.5), (20, 1.5)]);
    let set = crate::column::ColumnSet::declared([u32_tid], [f32_tid]);
    let pointer_path = table.get_owned_column(f32_tid).expect("f32 column").ptr_at(1);

    let result = table.with_column_set(&set, 1, |mut view| {
        let float = view.read(f32_tid).expect("f32 slot");
        assert!(float.bytes().is_none(), "typed rows never project as bytes");
        assert!(float.typed::<u32>().is_none(), "a slot projects only its own type");
        assert_eq!(float.as_ptr(), pointer_path);
        let float = float.typed::<f32>().expect("f32 row");
        let int = view
            .write(u32_tid)
            .expect("u32 slot")
            .typed_mut::<u32>()
            .expect("u32 row");
        *int += *float as u32;
        *int
    });

    assert_eq!(result, Some(21));
    assert_eq!(table.typed_slice::<u32>().expect("u32 column")[1], 21);
}

#[test]
fn column_set_projects_byte_rows_through_a_shared_slot() {
    let type_id = ComponentTypeId::next_dynamic();
    let registrations = IdMap::from_iter([(
        type_id,
        ColumnRegistration::raw(type_id, Layout::new::<u32>(), None, None),
    )]);
    let mut table = ArchetypeTable::new(ArchetypeId(1), &[type_id], &registrations);
    let bytes = 7u32.to_ne_bytes();
    let mut source = ByteSource::new(type_id, &bytes);
    table.push_row(Entity::new(0, 1), &mut [&mut source], &unchanged(&[type_id]));
    let set = crate::column::ColumnSet::declared([], [type_id]);

    let value = table.with_column_set(&set, 0, |view| {
        let slot = view.read(type_id).expect("byte slot");
        assert!(
            slot.typed::<u32>().is_none(),
            "byte rows never project as a typed value"
        );
        let row = slot.bytes().expect("byte row");
        u32::from_ne_bytes(row[..4].try_into().expect("u32 row"))
    });

    assert_eq!(value, Some(7));
}
