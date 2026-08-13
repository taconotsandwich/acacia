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
    _marker: PhantomData<fn() -> (Q, F)>,
}

impl<Q: WorldQuery, F: QueryFilter> QueryState<Q, F> {
    pub fn new(world: &World) -> Self {
        let mut access = Access::new();
        Q::update_access(&mut access);
        F::validate_query_access(&access);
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
        // SAFETY: `query_each` holds a shared `World` borrow and restricts `Q`
        // to `ReadOnlyWorldQuery`, so only declared shared access is used and
        // the world cannot be structurally mutated during iteration.
        let iter: QueryIter<'_, Q, F> =
            unsafe { QueryIter::new(self.archetypes(), None, read, ChangeCursor::START) };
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
        // SAFETY: `query_each_mut` retains exclusive access to the entire
        // `World` while the iterator runs, granting `Q` and `F` their declared
        // access and excluding structural mutation by any other operation.
        let iter: QueryIter<'_, Q, F> =
            unsafe { QueryIter::new(self.archetypes(), None, read, write_cursor) };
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
        // SAFETY: `query_each_tracked` keeps its shared `World` borrow while
        // the `ReadOnlyWorldQuery` consumes this reader's range, permitting the
        // declared reads without allowing structural mutation.
        let iter: QueryIter<'_, Q, F> =
            unsafe { QueryIter::new(self.archetypes(), None, read, ChangeCursor::START) };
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
        // SAFETY: `query_each_mut_tracked` exclusively borrows the `World`
        // through iteration and advances the reader only afterward, so `Q` and
        // `F` have their declared access with no intervening structural change.
        let iter: QueryIter<'_, Q, F> =
            unsafe { QueryIter::new(self.archetypes(), None, read, write_cursor) };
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
#[path = "state/tests.rs"]
mod tests;
