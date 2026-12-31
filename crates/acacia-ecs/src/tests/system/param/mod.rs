use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::Entity;

use super::*;
use crate::archetype::ArchetypeTable;
use crate::component::Health;
use crate::query::filter::{Changed, QueryFilter};
use crate::query::iter::TableGuard;
use crate::query::policy::{Active, QueryPolicy};
use crate::world_access::WorldAccess;

mod resource_changes;

static PARALLEL_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_SCAN_MATCH_CHECKS: AtomicUsize = AtomicUsize::new(0);
static CACHED_SOURCE_MATCH_CHECKS: AtomicUsize = AtomicUsize::new(0);

#[derive(acacia_derive::Component)]
#[component(clone = never)]
struct Rare(u32);

#[derive(crate::Component)]
#[component(clone = never)]
struct Historical<const N: usize>;

struct ActiveScanCountingFilter;

impl<P: QueryPolicy> QueryFilter<P> for ActiveScanCountingFilter {
    type Fetch<'w> = ();

    fn update_access(_access: &mut Access) {}

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        ACTIVE_SCAN_MATCH_CHECKS.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

struct CachedSourceCountingFilter;

impl<P: QueryPolicy> QueryFilter<P> for CachedSourceCountingFilter {
    type Fetch<'w> = ();

    fn update_access(_access: &mut Access) {}

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        CACHED_SOURCE_MATCH_CHECKS.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

fn create_empty_rare_archetype<const N: usize>(world: &mut World) {
    world.register_component::<Historical<N>>("Historical");
    let entity = world.spawn();
    world.add_component(entity, Rare(N as u32));
    world.add_component(entity, Historical::<N>);
    assert!(world.despawn(entity));
}

fn create_active_unrelated_archetype<const N: usize>(world: &mut World) {
    world.register_component::<Historical<N>>("Historical");
    let entity = world.spawn();
    world.add_component(entity, Historical::<N>);
}

macro_rules! for_historical_types {
    ($function:ident, $world:expr) => {
        $function::<0>($world);
        $function::<1>($world);
        $function::<2>($world);
        $function::<3>($world);
        $function::<4>($world);
        $function::<5>($world);
        $function::<6>($world);
        $function::<7>($world);
        $function::<8>($world);
        $function::<9>($world);
        $function::<10>($world);
        $function::<11>($world);
        $function::<12>($world);
        $function::<13>($world);
        $function::<14>($world);
        $function::<15>($world);
    };
}

struct ParallelCountingChangedHealth;

impl<P: QueryPolicy> QueryFilter<P> for ParallelCountingChangedHealth {
    type Fetch<'w> = <Changed<Health> as QueryFilter<P>>::Fetch<'w>;

    fn update_access(access: &mut Access) {
        <Changed<Health> as QueryFilter<P>>::update_access(access);
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        <Changed<Health> as QueryFilter<P>>::matches_archetype(table)
    }

    fn tracks_changes() -> bool {
        true
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        <Changed<Health> as QueryFilter<P>>::init_fetch(table)
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        <Changed<Health> as QueryFilter<P>>::matches_chunk(fetch, chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        PARALLEL_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
        <Changed<Health> as QueryFilter<P>>::matches_row(fetch, row, read)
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

    let read_state = <Query<'_, &Health, Active> as SystemParam>::init_state(&mut world);
    let write_state = <Query<'_, &mut Health, Active> as SystemParam>::init_state(&mut world);

    assert!(read_state.change_cursor.is_none());
    assert!(write_state.change_cursor.is_none());
}

#[test]
fn change_filtered_queries_allocate_independent_readers() {
    let mut world = World::new();
    world.register_component::<Health>("Health");

    let first = <Query<'_, &Health, Active, Changed<Health>> as SystemParam>::init_state(&mut world);
    let second = <Query<'_, &Health, Active, Changed<Health>> as SystemParam>::init_state(&mut world);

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
    world.get_component_mut::<Health>(changed_entity).unwrap().hp += 1;
    let read = ChangeRead::new(after, world.change_cursor());
    let table = world
        .archetypes()
        .tables()
        .find(|table| <Changed<Health> as QueryFilter<Active>>::matches_archetype(table) && !table.is_empty())
        .unwrap();

    let mut table_guard =
        TableGuard::<Entity, Active, ParallelCountingChangedHealth>::acquire(table, ChangeCursor::START, &[]);
    let TableGuard {
        guard,
        gate,
        filter,
        len,
    } = &mut table_guard;
    let fetch = <Entity as crate::query::WorldQuery>::fetch_mut(guard);
    PARALLEL_ROW_CHECKS.store(0, Ordering::SeqCst);
    let visited = AtomicUsize::new(0);
    Query::<'_, Entity, Active, ParallelCountingChangedHealth>::par_iterate_table(
        fetch,
        gate,
        filter,
        *len,
        read,
        &|entity| {
            assert_eq!(entity, changed_entity);
            visited.fetch_add(1, Ordering::SeqCst);
        },
    );

    assert_eq!(visited.load(Ordering::SeqCst), 1);
    assert_eq!(PARALLEL_ROW_CHECKS.load(Ordering::SeqCst), CHANGE_CHUNK_ROWS);
}

#[test]
fn historical_cache_uses_active_candidates_for_serial_and_parallel_iteration() {
    let mut world = World::new();
    world.register_component::<Rare>("Rare");
    for_historical_types!(create_empty_rare_archetype, &mut world);
    let live = world.spawn();
    world.add_component(live, Rare(77));

    let mut state = <Query<'_, &Rare, Active, ActiveScanCountingFilter> as SystemParam>::init_state(&mut world);
    assert!(world.archetypes().active_ids().len() * 2 < state.query_state.matched_archetypes().len());
    ACTIVE_SCAN_MATCH_CHECKS.store(0, Ordering::SeqCst);
    let cell = WorldAccess::from_world(&mut world);
    let query = <Query<'_, &Rare, Active, ActiveScanCountingFilter> as SystemParam>::get_param(&mut state, cell);
    assert!(ACTIVE_SCAN_MATCH_CHECKS.load(Ordering::SeqCst) > 0);

    ACTIVE_SCAN_MATCH_CHECKS.store(0, Ordering::SeqCst);
    assert_eq!(query.iter().map(|rare| rare.0).sum::<u32>(), 77);
    assert_eq!(ACTIVE_SCAN_MATCH_CHECKS.load(Ordering::SeqCst), 0);

    ACTIVE_SCAN_MATCH_CHECKS.store(0, Ordering::SeqCst);
    let parallel_sum = AtomicUsize::new(0);
    query.par_each(|rare| {
        parallel_sum.fetch_add(rare.0 as usize, Ordering::SeqCst);
    });
    assert_eq!(parallel_sum.load(Ordering::SeqCst), 77);
    assert_eq!(ACTIVE_SCAN_MATCH_CHECKS.load(Ordering::SeqCst), 0);
}

#[test]
fn selective_cache_stays_cached_for_serial_and_parallel_iteration() {
    let mut world = World::new();
    world.register_component::<Rare>("Rare");
    let rare_entity = world.spawn();
    world.add_component(rare_entity, Rare(91));
    for_historical_types!(create_active_unrelated_archetype, &mut world);

    let mut state = <Query<'_, &Rare, Active, CachedSourceCountingFilter> as SystemParam>::init_state(&mut world);
    assert_eq!(state.query_state.matched_archetypes().len(), 1);
    assert!(world.archetypes().active_ids().len() > 1);
    CACHED_SOURCE_MATCH_CHECKS.store(0, Ordering::SeqCst);
    let cell = WorldAccess::from_world(&mut world);
    let query = <Query<'_, &Rare, Active, CachedSourceCountingFilter> as SystemParam>::get_param(&mut state, cell);
    assert_eq!(CACHED_SOURCE_MATCH_CHECKS.load(Ordering::SeqCst), 0);

    CACHED_SOURCE_MATCH_CHECKS.store(0, Ordering::SeqCst);
    assert_eq!(query.iter().map(|rare| rare.0).sum::<u32>(), 91);
    assert_eq!(CACHED_SOURCE_MATCH_CHECKS.load(Ordering::SeqCst), 0);

    CACHED_SOURCE_MATCH_CHECKS.store(0, Ordering::SeqCst);
    let parallel_sum = AtomicUsize::new(0);
    query.par_each(|rare| {
        parallel_sum.fetch_add(rare.0 as usize, Ordering::SeqCst);
    });
    assert_eq!(parallel_sum.load(Ordering::SeqCst), 91);
    assert_eq!(CACHED_SOURCE_MATCH_CHECKS.load(Ordering::SeqCst), 0);
}

#[test]
fn query_over_two_tables_is_built_without_allocating() {
    let mut world = World::new();
    world.register_component::<Health>("Health");
    world.register_component::<Rare>("Rare");
    let plain = world.spawn();
    world.add_component(plain, Health { hp: 3 });
    let rare = world.spawn();
    world.add_component(rare, Health { hp: 4 });
    world.add_component(rare, Rare(1));
    let mut state = <Query<'_, &Health, Active> as SystemParam>::init_state(&mut world);
    assert_eq!(state.query_state.matched_archetypes().len(), 2);

    let (sum, allocations) = acacia_benchmark_support::allocations_during(|| {
        let cell = WorldAccess::from_world(&mut world);
        let query = <Query<'_, &Health, Active> as SystemParam>::get_param(&mut state, cell);
        query.iter().map(|health| health.hp).sum::<u32>()
    });

    assert_eq!(sum, 7);
    assert_eq!(allocations, 0);
}
