use std::marker::PhantomData;

use acacia_core::ArchetypeId;

use super::fetch::{ReadOnlyWorldQuery, WorldQuery};
use super::filter::QueryFilter;
use super::iter::QueryIter;
use crate::archetype::Archetypes;
use crate::change_detection::{ChangeCursor, ChangeRead, ChangeReader};
use crate::query::access::Access;
use crate::world::World;

/// Cached query state that tracks which archetypes match.
///
/// `update_archetypes` scans only tables appended since the previous update.
pub struct QueryState<Q: WorldQuery, F: QueryFilter = ()> {
    matched_archetypes: Vec<ArchetypeId>,
    scanned_table_count: usize,
    _marker: PhantomData<(Q, F)>,
}

// SAFETY: QueryState only contains Vec<ArchetypeId>, usize, and PhantomData.
// All actual data is Send + Sync. The PhantomData markers do not own any
// Q/F values.
unsafe impl<Q: WorldQuery, F: QueryFilter> Send for QueryState<Q, F> {}
unsafe impl<Q: WorldQuery, F: QueryFilter> Sync for QueryState<Q, F> {}

impl<Q: WorldQuery, F: QueryFilter> QueryState<Q, F> {
    pub fn new(world: &World) -> Self {
        let mut access = Access::new();
        Q::update_access(&mut access);
        let mut filter_access = Access::new();
        F::update_access(&mut filter_access);
        access.merge(&filter_access);

        let mut state = Self {
            matched_archetypes: Vec::new(),
            scanned_table_count: 0,
            _marker: PhantomData,
        };
        state.update_archetypes(world.archetypes());
        state
    }

    /// Inspect archetypes created since the previous update.
    pub fn update_archetypes(&mut self, archetypes: &Archetypes) {
        let tables = archetypes.tables_slice();
        assert!(
            self.scanned_table_count <= tables.len(),
            "archetype tables cannot shrink while a query state is active"
        );

        for table in &tables[self.scanned_table_count..] {
            if Q::matches_archetype(table) && F::matches_archetype(table) {
                // Include all matching archetypes, even empty ones.
                // The iterator will simply produce zero results for empty tables.
                self.matched_archetypes.push(table.id());
            }
        }
        self.scanned_table_count = tables.len();
    }

    pub fn matched_archetypes(&self) -> &[ArchetypeId] {
        &self.matched_archetypes
    }
}

// ---------------------------------------------------------------------------
// Temporary World helper methods for query iteration (testing API)
// ---------------------------------------------------------------------------

impl World {
    /// Iterate over all entities matching a read-only query, calling `f` for each result.
    ///
    /// This takes `&self` and therefore only supports read-only queries.
    /// For mutable queries, use `query_each_mut`.
    ///
    /// This is a convenience method for testing. Production systems will use
    /// `SystemParam`-based injection.
    pub fn query_each<Q: ReadOnlyWorldQuery, F: QueryFilter>(
        &self,
        mut f: impl FnMut(Q::Item<'_>),
    ) {
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        let iter: QueryIter<'_, Q, F> =
            QueryIter::new(self.archetypes(), None, read, ChangeCursor::START);
        for item in iter {
            f(item);
        }
    }

    /// Iterate with mutable access. Requires `&mut self` to guarantee exclusivity.
    pub fn query_each_mut<Q: WorldQuery, F: QueryFilter>(
        &mut self,
        mut f: impl FnMut(Q::Item<'_>),
    ) {
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        let write_cursor = self.next_change_cursor();
        let iter: QueryIter<'_, Q, F> = QueryIter::new(self.archetypes(), None, read, write_cursor);
        for item in iter {
            f(item);
        }
    }

    pub fn query_each_tracked<Q: ReadOnlyWorldQuery, F: QueryFilter>(
        &self,
        reader: &mut ChangeReader,
        mut f: impl FnMut(Q::Item<'_>),
    ) {
        let read = self.change_read(reader);
        let iter: QueryIter<'_, Q, F> =
            QueryIter::new(self.archetypes(), None, read, ChangeCursor::START);
        for item in iter {
            f(item);
        }
        reader.commit(read);
    }

    pub fn query_each_mut_tracked<Q: WorldQuery, F: QueryFilter>(
        &mut self,
        reader: &mut ChangeReader,
        mut f: impl FnMut(Q::Item<'_>),
    ) {
        let read = self.change_read(reader);
        let write_cursor = self.next_change_cursor();
        let iter: QueryIter<'_, Q, F> = QueryIter::new(self.archetypes(), None, read, write_cursor);
        for item in iter {
            f(item);
        }
        reader.advance_to(self.change_cursor());
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acacia_core::{ArchetypeId, Entity};

    use crate::archetype::ArchetypeTable;
    use crate::change_detection::{ChangeRead, ChangeReader, CHANGE_CHUNK_ROWS};
    use crate::component::{Health, Position, Tag, Velocity};
    use crate::query::access::Access;
    use crate::query::filter::{Added, Changed, QueryFilter, With, Without};
    use crate::world::World;

    static ARCHETYPE_CHECKS: AtomicUsize = AtomicUsize::new(0);
    static CHANGED_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);
    static ADDED_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);

    struct CountingArchetypes;

    unsafe impl QueryFilter for CountingArchetypes {
        fn matches_archetype(_table: &ArchetypeTable) -> bool {
            ARCHETYPE_CHECKS.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    struct CountingChangedHealth;

    unsafe impl QueryFilter for CountingChangedHealth {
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
            CHANGED_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
            <Changed<Health> as QueryFilter>::matches_row(table, row, read)
        }
    }

    struct CountingAddedHealth;

    unsafe impl QueryFilter for CountingAddedHealth {
        fn update_access(access: &mut Access) {
            <Added<Health> as QueryFilter>::update_access(access);
        }

        fn matches_archetype(table: &ArchetypeTable) -> bool {
            <Added<Health> as QueryFilter>::matches_archetype(table)
        }

        fn tracks_changes() -> bool {
            true
        }

        fn matches_chunk(table: &ArchetypeTable, chunk: usize, read: ChangeRead) -> bool {
            <Added<Health> as QueryFilter>::matches_chunk(table, chunk, read)
        }

        fn matches_row(table: &ArchetypeTable, row: usize, read: ChangeRead) -> bool {
            ADDED_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
            <Added<Health> as QueryFilter>::matches_row(table, row, read)
        }
    }

    #[test]
    fn query_single_component() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );
        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 4.0,
                y: 5.0,
                z: 6.0,
            },
        );

        let mut positions = Vec::new();
        world.query_each::<&Position, ()>(|pos| {
            positions.push(*pos);
        });
        assert_eq!(positions.len(), 2);
        assert!(positions.contains(&Position {
            x: 1.0,
            y: 2.0,
            z: 3.0
        }));
        assert!(positions.contains(&Position {
            x: 4.0,
            y: 5.0,
            z: 6.0
        }));
    }

    #[test]
    fn query_tuple() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        let mut count = 0;
        world.query_each::<(&Position, &Velocity), ()>(|(pos, vel)| {
            assert_eq!(pos.x, 1.0);
            assert_eq!(vel.y, 1.0);
            count += 1;
        });
        assert_eq!(count, 1);
    }

    #[test]
    fn query_mut_modifies() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 100 });

        world.query_each_mut::<&mut Health, ()>(|health| {
            health.hp = 50;
        });

        assert_eq!(world.get::<Health>(e), Some(&Health { hp: 50 }));
    }

    #[test]
    #[should_panic(expected = "attempted to write component")]
    fn query_rejects_duplicate_mutable_component_in_tuple() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 100 });

        world.query_each_mut::<(&mut Health, &mut Health), ()>(|(_, _)| {});
    }

    #[test]
    #[should_panic(expected = "after declaring a write")]
    fn query_rejects_mutable_and_shared_same_component_in_tuple() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 100 });

        world.query_each_mut::<(&mut Health, &Health), ()>(|(_, _)| {});
    }

    #[test]
    fn query_mut_with_added_filter_is_allowed() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 5 });

        let mut seen = 0;
        world.query_each_mut::<&mut Health, Added<Health>>(|health| {
            health.hp += 1;
            seen += 1;
        });

        assert_eq!(seen, 1);
        assert_eq!(world.get::<Health>(e), Some(&Health { hp: 6 }));
    }

    #[test]
    fn query_option_includes_missing() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e1,
            Velocity {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut results = Vec::new();
        world.query_each::<(&Position, Option<&Velocity>), ()>(|(pos, vel)| {
            results.push((pos.x, vel.is_some()));
        });
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn query_with_filter() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e1, Tag);

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut count = 0;
        world.query_each::<&Position, With<Tag>>(|_pos| {
            count += 1;
        });
        assert_eq!(count, 1, "only e1 has Tag");
    }

    #[test]
    fn query_without_filter() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e1, Tag);

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut count = 0;
        world.query_each::<&Position, Without<Tag>>(|_pos| {
            count += 1;
        });
        assert_eq!(count, 1, "only e2 lacks Tag");
    }

    #[test]
    fn query_combined_filters() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e1, Tag);
        world.insert(e1, Health { hp: 100 });

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e2, Tag);

        let e3 = world.spawn();
        world.insert(
            e3,
            Position {
                x: 3.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e3, Health { hp: 50 });

        let mut count = 0;
        world.query_each::<&Position, (With<Tag>, Without<Health>)>(|_pos| {
            count += 1;
        });
        assert_eq!(count, 1, "only e2 has Tag but not Health");
    }

    #[test]
    fn query_entity_fetch() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut entities = Vec::new();
        world.query_each::<(Entity, &Position), ()>(|(entity, _pos)| {
            entities.push(entity);
        });
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0], e1);
    }

    #[test]
    fn query_empty_result() {
        let mut world = World::new();
        world.spawn();

        let mut count = 0;
        world.query_each::<&Position, ()>(|_pos| {
            count += 1;
        });
        assert_eq!(count, 0);
    }

    #[test]
    fn query_multiple_archetypes() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e2,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        let mut count = 0;
        world.query_each::<&Position, ()>(|_pos| {
            count += 1;
        });
        assert_eq!(count, 2, "should find Position in both archetypes");
    }

    #[test]
    fn query_state_caches_archetypes() {
        use super::QueryState;

        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let state = QueryState::<&Position>::new(&world);
        assert_eq!(state.matched_archetypes().len(), 1);
    }

    #[test]
    fn query_state_initial_scan_includes_empty_archetype() {
        let mut world = World::new();
        let _ = world.spawn();

        let state = super::QueryState::<Entity>::new(&world);

        assert_eq!(state.matched_archetypes(), &[ArchetypeId::EMPTY]);
    }

    #[test]
    fn query_state_scans_only_appended_archetypes() {
        ARCHETYPE_CHECKS.store(0, Ordering::SeqCst);
        let mut world = World::new();
        let mut state = super::QueryState::<Entity, CountingArchetypes>::new(&world);

        assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 1);
        assert_eq!(state.matched_archetypes(), &[ArchetypeId::EMPTY]);

        state.update_archetypes(world.archetypes());
        assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 1);

        let entity = world.spawn();
        world.insert(
            entity,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );
        world.insert(
            entity,
            Velocity {
                x: 4.0,
                y: 5.0,
                z: 6.0,
            },
        );

        state.update_archetypes(world.archetypes());
        assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 3);
        let expected: Vec<_> = world
            .archetypes()
            .tables_slice()
            .iter()
            .map(ArchetypeTable::id)
            .collect();
        assert_eq!(state.matched_archetypes(), expected);

        state.update_archetypes(world.archetypes());
        assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 3);
        assert_eq!(state.matched_archetypes(), expected);
    }

    #[test]
    fn query_state_detects_new_archetypes() {
        use super::QueryState;

        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut state = QueryState::<&Position>::new(&world);
        assert_eq!(state.matched_archetypes().len(), 1);

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e2,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        state.update_archetypes(world.archetypes());
        assert_eq!(
            state.matched_archetypes().len(),
            2,
            "new archetype (Position+Velocity) should be matched"
        );
    }

    #[test]
    fn query_option_mut_modifies() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(e1, Health { hp: 100 });

        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        world.query_each_mut::<(&Position, Option<&mut Health>), ()>(|(_pos, health)| {
            if let Some(h) = health {
                h.hp = 42;
            }
        });

        assert_eq!(world.get::<Health>(e1), Some(&Health { hp: 42 }));
    }

    #[test]
    fn query_unit_matches_all_non_empty() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        let e2 = world.spawn();
        world.insert(e2, Tag);

        let mut count = 0;
        world.query_each::<(), ()>(|()| {
            count += 1;
        });
        assert!(
            count >= 2,
            "unit query should match all non-empty archetypes"
        );
    }

    // -----------------------------------------------------------------------
    // Added<T> tests
    // -----------------------------------------------------------------------

    #[test]
    fn added_filter_matches_spawned_entities() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut added = Vec::new();
        world.query_each::<(Entity, &Position), Added<Position>>(|(entity, _pos)| {
            added.push(entity);
        });
        assert_eq!(
            added.len(),
            2,
            "both newly spawned entities should be added"
        );
        assert!(added.contains(&e1));
        assert!(added.contains(&e2));
    }

    #[test]
    fn added_filter_matches_after_archetype_move() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut reader = ChangeReader::from_cursor(world.change_cursor());

        // Add Velocity, which triggers an archetype move. Only the new
        // component is added in the destination archetype.
        world.insert(
            e,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        let mut found_vel = false;
        world.query_each_tracked::<(Entity, &Velocity), Added<Velocity>>(
            &mut reader,
            |(entity, _vel)| {
                assert_eq!(entity, e);
                found_vel = true;
            },
        );
        assert!(
            found_vel,
            "Velocity should be marked as added after archetype move"
        );
    }

    #[test]
    fn added_filter_excludes_non_added_entities() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut reader = ChangeReader::from_cursor(world.change_cursor());

        // Spawn e2 fresh -- only e2 should be "added".
        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut added = Vec::new();
        world.query_each_tracked::<(Entity, &Position), Added<Position>>(
            &mut reader,
            |(entity, _pos)| {
                added.push(entity);
            },
        );
        assert_eq!(added.len(), 1, "only the newly added entity should match");
        assert_eq!(added[0], e2);
    }

    #[test]
    fn tracked_reader_consumes_added_changes() {
        let mut world = World::new();
        let mut reader = ChangeReader::from_start();
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut count_before = 0;
        world.query_each_tracked::<&Position, Added<Position>>(&mut reader, |_pos| {
            count_before += 1;
        });
        assert_eq!(count_before, 1, "added change should be visible once");

        let mut count_after = 0;
        world.query_each_tracked::<&Position, Added<Position>>(&mut reader, |_pos| {
            count_after += 1;
        });
        assert_eq!(
            count_after, 0,
            "the reader should not observe the same addition twice"
        );
    }

    #[test]
    fn changed_filter_skips_clean_chunks_before_row_checks() {
        let mut world = World::new();
        let mut entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 3);
        for hp in 0..(CHANGE_CHUNK_ROWS * 3) {
            let entity = world.spawn();
            world.insert(entity, Health { hp: hp as u32 });
            entities.push(entity);
        }

        let mut reader = ChangeReader::from_cursor(world.change_cursor());
        let changed_entity = entities[CHANGE_CHUNK_ROWS + 6];
        world
            .get_component_mut::<Health>(changed_entity)
            .unwrap()
            .hp += 1;
        let added_only_entity = world.spawn();
        world.insert(added_only_entity, Health { hp: 500 });
        CHANGED_ROW_CHECKS.store(0, Ordering::SeqCst);

        let mut seen = Vec::new();
        world.query_each_tracked::<Entity, CountingChangedHealth>(&mut reader, |entity| {
            seen.push(entity);
        });

        assert_eq!(seen, vec![changed_entity]);
        assert_eq!(CHANGED_ROW_CHECKS.load(Ordering::SeqCst), CHANGE_CHUNK_ROWS);
    }

    #[test]
    fn added_filter_uses_only_added_chunk_summary() {
        let mut world = World::new();
        let mut existing_entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 2);
        for hp in 0..(CHANGE_CHUNK_ROWS * 2) {
            let entity = world.spawn();
            world.insert(entity, Health { hp: hp as u32 });
            existing_entities.push(entity);
        }

        let mut reader = ChangeReader::from_cursor(world.change_cursor());
        world
            .get_component_mut::<Health>(existing_entities[0])
            .unwrap()
            .hp += 1;
        let added_entity = world.spawn();
        world.insert(added_entity, Health { hp: 999 });
        ADDED_ROW_CHECKS.store(0, Ordering::SeqCst);

        let mut seen = Vec::new();
        world.query_each_tracked::<Entity, CountingAddedHealth>(&mut reader, |entity| {
            seen.push(entity);
        });

        assert_eq!(seen, vec![added_entity]);
        assert_eq!(ADDED_ROW_CHECKS.load(Ordering::SeqCst), 1);
    }
}
