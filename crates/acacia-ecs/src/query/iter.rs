use core::slice;

use acacia_core::{ArchetypeId, ComponentTypeId};
use smallvec::SmallVec;

use crate::archetype::{ArchetypeTable, Archetypes};
use crate::change_detection::{CHANGE_CHUNK_ROWS, ChangeCursor, ChangeRead};
use crate::query::access::Access;

use super::fetch::{ReadOnlyWorldQuery, RequiredComponents, WorldQuery};
use super::filter::QueryFilter;
use super::policy::{ActivityPolicy, QueryPolicy, RowGate, policy_matches_table};

pub(crate) struct TableGuard<'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> {
    pub(crate) guard: Q::Guard<'w>,
    pub(crate) gate: RowGate<'w>,
    pub(crate) filter: F::Fetch<'w>,
    pub(crate) len: usize,
}

impl<'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> TableGuard<'w, Q, P, F> {
    pub(crate) fn acquire(table: &'w ArchetypeTable, write_cursor: ChangeCursor, required: &[ComponentTypeId]) -> Self {
        Self {
            guard: Q::init_guard(table, write_cursor, P::KIND),
            gate: RowGate::new(table, required),
            filter: F::init_fetch(table),
            len: table.len(),
        }
    }
}

pub(crate) fn matches_table<Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>>(table: &ArchetypeTable) -> bool {
    Q::matches_archetype(table) && policy_matches_table::<P>(table) && F::matches_archetype(table)
}

/// Whether a chunk whose active rows are `active_mask` can hold a row the
/// query visits.
pub(crate) fn chunk_visible<P: QueryPolicy, F: QueryFilter<P>>(
    active_mask: u64,
    filter: &F::Fetch<'_>,
    chunk: usize,
    read: ChangeRead,
) -> bool {
    (P::KIND == ActivityPolicy::IncludeInactive || active_mask != 0) && F::matches_chunk(filter, chunk, read)
}

/// Whether the query visits `row` of a chunk that passed
/// [`chunk_visible`], and if so whether the row is active.
pub(crate) fn row_visible<P: QueryPolicy, F: QueryFilter<P>>(
    active_mask: u64,
    filter: &F::Fetch<'_>,
    row: usize,
    read: ChangeRead,
) -> Option<bool> {
    let active = active_mask & (1 << (row % CHANGE_CHUNK_ROWS)) != 0;
    ((P::KIND == ActivityPolicy::IncludeInactive || active) && F::matches_row(filter, row, read)).then_some(active)
}

/// Validate the query's access and collect the components it requires.
/// The tables one query run holds. A query over one or two tables, the usual
/// case, keeps them in place and allocates nothing.
pub(crate) type TableGuards<'w, Q, P, F> = SmallVec<[TableGuard<'w, Q, P, F>; 2]>;

fn validated_required_components<Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>>() -> RequiredComponents {
    let mut access = Access::new();
    Q::update_access(&mut access);
    F::validate_query_access(&access);
    let mut filter_access = Access::new();
    F::update_access(&mut filter_access);
    access.merge(&filter_access);
    required_components::<Q>()
}

fn required_components<Q: WorldQuery>() -> RequiredComponents {
    let mut required = RequiredComponents::new();
    Q::required_components(&mut required);
    required
}

pub(crate) fn acquire_matched<'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>>(
    archetypes: &'w Archetypes,
    cached: Option<&[ArchetypeId]>,
    write_cursor: ChangeCursor,
) -> TableGuards<'w, Q, P, F> {
    // A cached list comes from a QueryState, which validated the access when
    // it was built.
    let required = if cached.is_some() {
        required_components::<Q>()
    } else {
        validated_required_components::<Q, P, F>()
    };

    let mut tables = TableGuards::new();
    if let Some(cached) = cached.filter(|ids| !archetypes.should_scan_active(ids.len())) {
        tables.reserve(cached.len());
        for &id in cached {
            let table = archetypes.get(id);
            if !table.is_empty() {
                tables.push(TableGuard::acquire(table, write_cursor, &required));
            }
        }
        return tables;
    }

    for &id in archetypes.active_ids() {
        let table = archetypes.get(id);
        if matches_table::<Q, P, F>(table) && !table.is_empty() {
            tables.push(TableGuard::acquire(table, write_cursor, &required));
        }
    }
    tables
}

pub struct QueryIter<'q, 'w, Q: ReadOnlyWorldQuery, P: QueryPolicy, F: QueryFilter<P> = ()> {
    tables: slice::Iter<'q, TableGuard<'w, Q, P, F>>,
    current: Option<TableRows<'q, 'w, Q, P, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, P: QueryPolicy, F: QueryFilter<P>> QueryIter<'q, 'w, Q, P, F> {
    pub(crate) fn new(tables: &'q [TableGuard<'w, Q, P, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, P: QueryPolicy, F: QueryFilter<P>> Iterator for QueryIter<'q, 'w, Q, P, F> {
    type Item = P::Item<Q::Item<'q>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            if !F::matches_any_row(&table.filter, self.read) {
                continue;
            }
            self.current = Some(TableRows {
                fetch: Q::fetch_shared(&table.guard),
                gate: &table.gate,
                filter: &table.filter,
                row: 0,
                active_mask: 0,
                len: table.len,
            });
        }
    }
}

pub struct QueryIterMut<'q, 'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P> = ()> {
    tables: slice::IterMut<'q, TableGuard<'w, Q, P, F>>,
    current: Option<TableRows<'q, 'w, Q, P, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> QueryIterMut<'q, 'w, Q, P, F> {
    pub(crate) fn new(tables: &'q mut [TableGuard<'w, Q, P, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter_mut(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> Iterator for QueryIterMut<'q, 'w, Q, P, F> {
    type Item = P::Item<Q::Item<'q>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            let TableGuard {
                guard,
                gate,
                filter,
                len,
            } = table;
            if !F::matches_any_row(filter, self.read) {
                continue;
            }
            self.current = Some(TableRows {
                fetch: Q::fetch_mut(guard),
                gate,
                filter,
                row: 0,
                active_mask: 0,
                len: *len,
            });
        }
    }
}

struct TableRows<'q, 'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> {
    fetch: Q::Fetch<'q>,
    gate: &'q RowGate<'w>,
    filter: &'q F::Fetch<'w>,
    row: usize,
    active_mask: u64,
    len: usize,
}

impl<'q, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> TableRows<'q, '_, Q, P, F> {
    fn next(&mut self, read: ChangeRead) -> Option<P::Item<Q::Item<'q>>> {
        while self.row < self.len {
            if self.row.is_multiple_of(CHANGE_CHUNK_ROWS) {
                let chunk = self.row / CHANGE_CHUNK_ROWS;
                self.active_mask = self.gate.active_mask(chunk);
                if !chunk_visible::<P, F>(self.active_mask, self.filter, chunk, read) {
                    self.row = self.row.saturating_add(CHANGE_CHUNK_ROWS).min(self.len);
                    continue;
                }
            }

            let row = self.row;
            self.row += 1;
            let Some(active) = row_visible::<P, F>(self.active_mask, self.filter, row, read) else {
                continue;
            };
            let item = Q::fetch(&mut self.fetch, row);
            return Some(P::item(active, item));
        }
        None
    }
}

/// One entity's row of a query, from [`World::query_one`] or
/// [`World::query_one_mut`]. Holds the row's column borrows until dropped.
///
/// [`World::query_one`]: crate::World::query_one
/// [`World::query_one_mut`]: crate::World::query_one_mut
pub struct QueryOne<'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P> = ()> {
    table: TableGuard<'w, Q, P, F>,
    row: usize,
    active: bool,
}

impl<'w, Q: WorldQuery, P: QueryPolicy, F: QueryFilter<P>> QueryOne<'w, Q, P, F> {
    /// The row of the table `archetype` when the query visits it, under the
    /// rule iteration applies to every row.
    pub(crate) fn acquire(
        archetypes: &'w Archetypes,
        archetype: ArchetypeId,
        row: usize,
        read: ChangeRead,
        write_cursor: ChangeCursor,
    ) -> Option<Self> {
        let table = archetypes.get(archetype);
        if !matches_table::<Q, P, F>(table) {
            return None;
        }
        // A lookup runs once per entity, so it skips the access validation a
        // walk runs once: the column locks still reject conflicting access.
        let table = TableGuard::acquire(table, write_cursor, &required_components::<Q>());
        let chunk = row / CHANGE_CHUNK_ROWS;
        let active_mask = table.gate.active_mask(chunk);
        if !chunk_visible::<P, F>(active_mask, &table.filter, chunk, read) {
            return None;
        }
        let active = row_visible::<P, F>(active_mask, &table.filter, row, read)?;
        Some(Self { table, row, active })
    }

    pub fn get_mut(&mut self) -> P::Item<Q::Item<'_>> {
        let mut fetch = Q::fetch_mut(&mut self.table.guard);
        P::item(self.active, Q::fetch(&mut fetch, self.row))
    }
}

impl<Q: ReadOnlyWorldQuery, P: QueryPolicy, F: QueryFilter<P>> QueryOne<'_, Q, P, F> {
    pub fn get(&self) -> P::Item<Q::Item<'_>> {
        let mut fetch = Q::fetch_shared(&self.table.guard);
        P::item(self.active, Q::fetch(&mut fetch, self.row))
    }
}
