use alloc::vec::Vec;
use core::marker::PhantomData;

use acacia_core::{ArchetypeId, Entity};

use super::fetch::{ReadOnlyWorldQuery, WorldQuery};
use super::filter::QueryFilter;
use super::iter::{matches_table, QueryOne};
use super::policy::ActivityPolicy;
use crate::archetype::Archetypes;
use crate::change_detection::{ChangeCursor, ChangeRead, ChangeReader};
use crate::query::access::Access;
use crate::system::param::Query;
use crate::world::World;

type QueryParameters<Q, P, F> = fn() -> (Q, P, F);

/// Cached query state that tracks which archetypes match.
///
/// `update_archetypes` scans only tables appended since the previous update.
pub struct QueryState<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P> = ()> {
    matched_archetypes: Vec<ArchetypeId>,
    scanned_table_count: usize,
    _marker: PhantomData<QueryParameters<Q, P, F>>,
}

impl<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> QueryState<Q, P, F> {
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
            if matches_table::<Q, P, F>(table) {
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
// World query iteration helpers (`World::query_each*`)
// ---------------------------------------------------------------------------

impl World {
    /// Iterate over all entities matching a read-only query, calling `f` for each result.
    ///
    /// This takes `&self` and therefore only supports read-only queries.
    /// For mutable queries, use `query_each_mut`.
    ///
    /// Production systems iterate the world through these helpers: the render2d,
    /// render3d, terrain, navigation, material, post-processing and UI crates all
    /// call them.
    pub fn query_each<Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &self,
        f: impl FnMut(P::Item<Q::Item<'_>>),
    ) {
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        Query::<Q, P, F>::acquire(self.archetypes(), None, read, ChangeCursor::START).each(f);
    }

    /// Iterate with mutable access. Requires `&mut self` to guarantee exclusivity.
    pub fn query_each_mut<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &mut self,
        f: impl FnMut(P::Item<Q::Item<'_>>),
    ) {
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        let write_cursor = self.next_change_cursor();
        Query::<Q, P, F>::acquire(self.archetypes(), None, read, write_cursor).each_mut(f);
    }

    /// The row of `entity` when a read-only query visits it: the rule
    /// [`query_each`](Self::query_each) applies to every row, applied to one.
    pub fn query_one<Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &self,
        entity: Entity,
    ) -> Option<QueryOne<'_, Q, P, F>> {
        let (archetype, row) = self.query_row(entity)?;
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        QueryOne::acquire(self.archetypes(), archetype, row, read, ChangeCursor::START)
    }

    /// The row of `entity` when a query visits it, with mutable access.
    pub fn query_one_mut<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &mut self,
        entity: Entity,
    ) -> Option<QueryOne<'_, Q, P, F>> {
        let (archetype, row) = self.query_row(entity)?;
        let read = ChangeRead::new(ChangeCursor::START, self.change_cursor());
        let write_cursor = self.next_change_cursor();
        QueryOne::acquire(self.archetypes(), archetype, row, read, write_cursor)
    }

    /// Where `entity`'s row lives. A reserved entity has no row yet, so no
    /// query visits it.
    fn query_row(&self, entity: Entity) -> Option<(ArchetypeId, usize)> {
        self.entity_location(entity)
            .filter(|&(_, row)| row != u32::MAX as usize)
    }

    pub fn query_each_tracked<Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &self,
        reader: &mut ChangeReader,
        f: impl FnMut(P::Item<Q::Item<'_>>),
    ) {
        let read = self.change_read(reader);
        Query::<Q, P, F>::acquire(self.archetypes(), None, read, ChangeCursor::START).each(f);
        reader.commit(read);
    }

    pub fn query_each_mut_tracked<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
        &mut self,
        reader: &mut ChangeReader,
        f: impl FnMut(P::Item<Q::Item<'_>>),
    ) {
        let read = self.change_read(reader);
        let write_cursor = self.next_change_cursor();
        Query::<Q, P, F>::acquire(self.archetypes(), None, read, write_cursor).each_mut(f);
        reader.advance_to(self.change_cursor());
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/query/state/mod.rs"]
mod tests;
