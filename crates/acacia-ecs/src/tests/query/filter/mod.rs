use acacia_core::ArchetypeId;

use super::*;
use crate::change_detection::ChangeCursor;
use crate::query::policy::Active;

struct Eligible;
struct Ineligible;

impl<P: QueryPolicy> QueryFilter<P> for Eligible {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

    fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
        true
    }
}

impl<P: QueryPolicy> QueryFilter<P> for Ineligible {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

    fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
        false
    }
}

#[test]
fn tuple_chunk_eligibility_is_a_conjunction() {
    let archetypes = crate::archetype::Archetypes::new();
    let table = archetypes.get(ArchetypeId::EMPTY);
    let read = ChangeRead::new(ChangeCursor::START, ChangeCursor::START);
    let eligible = <(Eligible, Eligible) as QueryFilter<Active>>::init_fetch(table);
    let left_ineligible = <(Eligible, Ineligible) as QueryFilter<Active>>::init_fetch(table);
    let right_ineligible = <(Ineligible, Eligible) as QueryFilter<Active>>::init_fetch(table);

    assert!(<(Eligible, Eligible) as QueryFilter<Active>>::matches_chunk(
        &eligible, 0, read
    ));
    assert!(!<(Eligible, Ineligible) as QueryFilter<Active>>::matches_chunk(
        &left_ineligible,
        0,
        read
    ));
    assert!(!<(Ineligible, Eligible) as QueryFilter<Active>>::matches_chunk(
        &right_ineligible,
        0,
        read
    ));
}

/// Passes no table, and holds that nobody looks into one it did not pass.
struct NoRow;

impl<P: QueryPolicy> QueryFilter<P> for NoRow {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

    fn matches_any_row(_fetch: &Self::Fetch<'_>, _read: ChangeRead) -> bool {
        false
    }

    fn matches_chunk(_fetch: &Self::Fetch<'_>, chunk: usize, _read: ChangeRead) -> bool {
        panic!("chunk {chunk} of a table no row of which can pass");
    }
}

#[test]
fn a_walk_leaves_out_a_table_no_row_of_which_can_pass() {
    use crate::component::Health;

    let mut world = crate::World::new();
    let entity = world.spawn();
    world.insert(entity, Health { hp: 1 });
    let visited = core::sync::atomic::AtomicUsize::new(0);
    let visit = || {
        visited.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    };

    world.query_each::<&Health, Active, NoRow>(|_| visit());
    world.query_each_mut::<&mut Health, Active, NoRow>(|_| visit());
    let read = ChangeRead::new(ChangeCursor::START, world.change_cursor());
    let query =
        || crate::Query::<&Health, Active, (NoRow, Eligible)>::acquire(world.archetypes(), None, read, read.after());
    query().par_each(|_| visit());
    query().par_each_mut(|_| visit());

    assert_eq!(visited.into_inner(), 0);
}

#[test]
fn a_change_filter_passes_a_table_only_while_a_row_can_match() {
    use crate::component::Health;

    let mut world = crate::World::new();
    let entity = world.spawn();
    world.insert(entity, Health { hp: 1 });
    let changed = |world: &crate::World, after| {
        let table = world.archetypes().get(world.entity_location(entity).unwrap().0);
        let read = ChangeRead::new(after, world.change_cursor());
        let fetch = <Changed<Health> as QueryFilter<Active>>::init_fetch(table);
        [
            <Changed<Health> as QueryFilter<Active>>::matches_any_row(&fetch, read),
            <Added<Health> as QueryFilter<Active>>::matches_any_row(&fetch, read),
        ]
    };

    assert!(changed(&world, ChangeCursor::START)[1]);
    let settled = world.change_cursor();
    assert_eq!(changed(&world, settled), [false, false]);

    world.get_component_mut::<Health>(entity).unwrap().hp = 2;
    assert_eq!(changed(&world, settled), [true, false]);

    // Active again, the row is new to a query of active rows.
    let settled = world.change_cursor();
    world.set_active(entity, false);
    world.set_active(entity, true);
    assert_eq!(changed(&world, settled), [true, true]);
}

#[test]
fn a_deactivation_filter_passes_a_table_only_after_a_row_went_inactive() {
    use crate::component::Health;
    use crate::query::policy::IncludeInactive;

    let mut world = crate::World::new();
    let entity = world.spawn();
    world.insert(entity, Health { hp: 1 });
    let settled = world.change_cursor();
    let deactivated = |world: &crate::World| {
        let table = world.archetypes().get(world.entity_location(entity).unwrap().0);
        let read = ChangeRead::new(settled, world.change_cursor());
        let fetch = <Deactivated<Health> as QueryFilter<IncludeInactive>>::init_fetch(table);
        <Deactivated<Health> as QueryFilter<IncludeInactive>>::matches_any_row(&fetch, read)
    };

    world.get_component_mut::<Health>(entity).unwrap().hp = 2;
    assert!(!deactivated(&world));

    world.set_active(entity, false);
    assert!(deactivated(&world));
}
