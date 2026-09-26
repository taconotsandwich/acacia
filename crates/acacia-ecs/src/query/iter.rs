use alloc::vec::Vec;
use core::slice;

use acacia_core::ArchetypeId;

use crate::archetype::{ArchetypeTable, Archetypes};
use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::query::access::Access;

use super::fetch::{ReadOnlyWorldQuery, WorldQuery};
use super::filter::QueryFilter;
use super::policy::ActivityPolicy;

pub(crate) struct TableGuard<'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> {
    pub(crate) guard: Q::Guard<'w>,
    pub(crate) policy: P::Fetch<'w>,
    pub(crate) filter: F::Fetch<'w>,
    pub(crate) len: usize,
}

impl<'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> TableGuard<'w, Q, P, F> {
    pub(crate) fn acquire(table: &'w ArchetypeTable, write_cursor: ChangeCursor) -> Self {
        Self {
            guard: Q::init_guard(table, write_cursor),
            policy: P::init_fetch(table),
            filter: F::init_fetch(table),
            len: table.len(),
        }
    }
}

pub(crate) fn matches_table<Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
    table: &ArchetypeTable,
) -> bool {
    Q::matches_archetype(table) && P::matches_table(table) && F::matches_archetype(table)
}

pub(crate) fn acquire_matched<'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>>(
    archetypes: &'w Archetypes,
    cached: Option<&[ArchetypeId]>,
    write_cursor: ChangeCursor,
) -> Vec<TableGuard<'w, Q, P, F>> {
    let mut access = Access::new();
    Q::update_access(&mut access);
    F::validate_query_access(&access);
    let mut filter_access = Access::new();
    F::update_access(&mut filter_access);
    access.merge(&filter_access);

    let mut tables = Vec::new();
    if let Some(cached) = cached.filter(|ids| !archetypes.should_scan_active(ids.len())) {
        for &id in cached {
            let table = archetypes.get(id);
            if !table.is_empty() {
                tables.push(TableGuard::acquire(table, write_cursor));
            }
        }
        return tables;
    }

    for &id in archetypes.active_ids() {
        let table = archetypes.get(id);
        if matches_table::<Q, P, F>(table) && !table.is_empty() {
            tables.push(TableGuard::acquire(table, write_cursor));
        }
    }
    tables
}

pub struct QueryIter<'q, 'w, Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P> = ()> {
    tables: slice::Iter<'q, TableGuard<'w, Q, P, F>>,
    current: Option<TableRows<'q, 'w, Q, P, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P>>
    QueryIter<'q, 'w, Q, P, F>
{
    pub(crate) fn new(tables: &'q [TableGuard<'w, Q, P, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, P: ActivityPolicy, F: QueryFilter<P>> Iterator
    for QueryIter<'q, 'w, Q, P, F>
{
    type Item = P::Item<Q::Item<'q>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            self.current = Some(TableRows {
                fetch: Q::fetch_shared(&table.guard),
                policy: table.policy,
                filter: &table.filter,
                row: 0,
                len: table.len,
            });
        }
    }
}

pub struct QueryIterMut<'q, 'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P> = ()> {
    tables: slice::IterMut<'q, TableGuard<'w, Q, P, F>>,
    current: Option<TableRows<'q, 'w, Q, P, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> QueryIterMut<'q, 'w, Q, P, F> {
    pub(crate) fn new(tables: &'q mut [TableGuard<'w, Q, P, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter_mut(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> Iterator
    for QueryIterMut<'q, 'w, Q, P, F>
{
    type Item = P::Item<Q::Item<'q>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            let TableGuard {
                guard,
                policy,
                filter,
                len,
            } = table;
            self.current = Some(TableRows {
                fetch: Q::fetch_mut(guard),
                policy: *policy,
                filter,
                row: 0,
                len: *len,
            });
        }
    }
}

struct TableRows<'q, 'w, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> {
    fetch: Q::Fetch<'q>,
    policy: P::Fetch<'w>,
    filter: &'q F::Fetch<'w>,
    row: usize,
    len: usize,
}

impl<'q, Q: WorldQuery, P: ActivityPolicy, F: QueryFilter<P>> TableRows<'q, '_, Q, P, F> {
    fn next(&mut self, read: ChangeRead) -> Option<P::Item<Q::Item<'q>>> {
        while self.row < self.len {
            if self.row.is_multiple_of(CHANGE_CHUNK_ROWS) {
                let chunk = self.row / CHANGE_CHUNK_ROWS;
                if !P::matches_chunk(self.policy, chunk)
                    || !F::matches_chunk(self.filter, chunk, read)
                {
                    self.row = self.row.saturating_add(CHANGE_CHUNK_ROWS).min(self.len);
                    continue;
                }
            }

            let row = self.row;
            self.row += 1;
            if !P::matches_row(self.policy, row) || !F::matches_row(self.filter, row, read) {
                continue;
            }
            let item = Q::fetch(&mut self.fetch, row);
            return Some(P::item(self.policy, row, item));
        }
        None
    }
}
