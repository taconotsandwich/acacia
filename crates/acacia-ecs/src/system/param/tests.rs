use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::Entity;

use super::*;
use crate::archetype::ArchetypeTable;
use crate::component::Health;
use crate::query::filter::{Changed, QueryFilter};

static PARALLEL_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);

struct ParallelCountingChangedHealth;

unsafe impl QueryFilter for ParallelCountingChangedHealth {
    fn update_access(access: &mut Access) {
        <Changed<Health> as QueryFilter>::update_access(access);
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        <Changed<Health> as QueryFilter>::matches_archetype(table)
    }

    fn tracks_changes() -> bool {
        true
    }

    fn matches_chunk(table: &ArchetypeTable, chunk: usize, read: ChangeRead) -> bool {
        <Changed<Health> as QueryFilter>::matches_chunk(table, chunk, read)
    }

    fn matches_row(table: &ArchetypeTable, row: usize, read: ChangeRead) -> bool {
        PARALLEL_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
        <Changed<Health> as QueryFilter>::matches_row(table, row, read)
    }
}

#[test]
fn commands_declares_entity_allocator_write_access() {
    let state = CommandsState {
        queue: CommandQueue::new(),
    };
    let mut access = Access::new();
    <Commands<'_> as SystemParam>::update_access(&state, &mut access);
    assert!(access.writes_entity_allocator());
}

#[test]
fn commands_declares_world_structural_allocation_write_access() {
    let state = CommandsState {
        queue: CommandQueue::new(),
    };
    let mut access = Access::new();
    <Commands<'_> as SystemParam>::update_access(&state, &mut access);
    assert!(access.writes_world_structural_allocation());
}

#[test]
fn ordinary_queries_do_not_allocate_change_readers() {
    let mut world = World::new();
    world.register_component::<Health>("Health");

    let read_state = <Query<'_, &Health> as SystemParam>::init_state(&mut world);
    let write_state = <Query<'_, &mut Health> as SystemParam>::init_state(&mut world);

    assert!(read_state.change_cursor.is_none());
    assert!(write_state.change_cursor.is_none());
}

#[test]
fn change_filtered_queries_allocate_independent_readers() {
    let mut world = World::new();
    world.register_component::<Health>("Health");

    let first = <Query<'_, &Health, Changed<Health>> as SystemParam>::init_state(&mut world);
    let second = <Query<'_, &Health, Changed<Health>> as SystemParam>::init_state(&mut world);

    assert_eq!(first.change_cursor, Some(world.change_cursor()));
    assert_eq!(second.change_cursor, Some(world.change_cursor()));
}

#[test]
fn parallel_change_filter_skips_clean_chunks_before_row_checks() {
    let mut world = World::new();
    let mut entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 3);
    for hp in 0..(CHANGE_CHUNK_ROWS * 3) {
        let entity = world.spawn();
        world.insert(entity, Health { hp: hp as u32 });
        entities.push(entity);
    }

    let after = world.change_cursor();
    let changed_entity = entities[CHANGE_CHUNK_ROWS + 6];
    world
        .get_component_mut::<Health>(changed_entity)
        .unwrap()
        .hp += 1;
    let read = ChangeRead::new(after, world.change_cursor());
    let table = world
        .archetypes()
        .tables_iter()
        .find(|table| {
            <Changed<Health> as QueryFilter>::matches_archetype(table) && !table.is_empty()
        })
        .unwrap();

    PARALLEL_ROW_CHECKS.store(0, Ordering::SeqCst);
    let visited = AtomicUsize::new(0);
    Query::<'_, Entity, ParallelCountingChangedHealth>::par_iterate_table(
        table,
        read,
        ChangeCursor::START,
        &|entity| {
            assert_eq!(entity, changed_entity);
            visited.fetch_add(1, Ordering::SeqCst);
        },
    );

    assert_eq!(visited.load(Ordering::SeqCst), 1);
    assert_eq!(
        PARALLEL_ROW_CHECKS.load(Ordering::SeqCst),
        CHANGE_CHUNK_ROWS
    );
}
