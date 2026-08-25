use alloc::vec::Vec;
use core::slice;

use acacia_core::ArchetypeId;

use crate::archetype::{ArchetypeTable, Archetypes};
use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::query::access::Access;

use super::fetch::{ReadOnlyWorldQuery, WorldQuery};
use super::filter::QueryFilter;

pub(crate) struct TableGuard<'w, Q: WorldQuery, F: QueryFilter> {
    pub(crate) guard: Q::Guard<'w>,
    pub(crate) filter: F::Fetch<'w>,
    pub(crate) len: usize,
}

impl<'w, Q: WorldQuery, F: QueryFilter> TableGuard<'w, Q, F> {
    pub(crate) fn acquire(table: &'w ArchetypeTable, write_cursor: ChangeCursor) -> Self {
        Self {
            guard: Q::init_guard(table, write_cursor),
            filter: F::init_fetch(table),
            len: table.len(),
        }
    }
}

pub(crate) fn acquire_matched<'w, Q: WorldQuery, F: QueryFilter>(
    archetypes: &'w Archetypes,
    cached: Option<&[ArchetypeId]>,
    write_cursor: ChangeCursor,
) -> Vec<TableGuard<'w, Q, F>> {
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
        if Q::matches_archetype(table) && F::matches_archetype(table) && !table.is_empty() {
            tables.push(TableGuard::acquire(table, write_cursor));
        }
    }
    tables
}

pub struct QueryIter<'q, 'w, Q: ReadOnlyWorldQuery, F: QueryFilter = ()> {
    tables: slice::Iter<'q, TableGuard<'w, Q, F>>,
    current: Option<TableRows<'q, 'w, Q, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, F: QueryFilter> QueryIter<'q, 'w, Q, F> {
    pub(crate) fn new(tables: &'q [TableGuard<'w, Q, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: ReadOnlyWorldQuery, F: QueryFilter> Iterator for QueryIter<'q, 'w, Q, F> {
    type Item = Q::Item<'q>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            self.current = Some(TableRows {
                fetch: Q::fetch_shared(&table.guard),
                filter: &table.filter,
                row: 0,
                len: table.len,
            });
        }
    }
}

pub struct QueryIterMut<'q, 'w, Q: WorldQuery, F: QueryFilter = ()> {
    tables: slice::IterMut<'q, TableGuard<'w, Q, F>>,
    current: Option<TableRows<'q, 'w, Q, F>>,
    read: ChangeRead,
}

impl<'q, 'w, Q: WorldQuery, F: QueryFilter> QueryIterMut<'q, 'w, Q, F> {
    pub(crate) fn new(tables: &'q mut [TableGuard<'w, Q, F>], read: ChangeRead) -> Self {
        Self {
            tables: tables.iter_mut(),
            current: None,
            read,
        }
    }
}

impl<'q, 'w, Q: WorldQuery, F: QueryFilter> Iterator for QueryIterMut<'q, 'w, Q, F> {
    type Item = Q::Item<'q>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.current.as_mut().and_then(|rows| rows.next(self.read)) {
                return Some(item);
            }

            let table = self.tables.next()?;
            let TableGuard { guard, filter, len } = table;
            self.current = Some(TableRows {
                fetch: Q::fetch_mut(guard),
                filter,
                row: 0,
                len: *len,
            });
        }
    }
}

struct TableRows<'q, 'w, Q: WorldQuery, F: QueryFilter> {
    fetch: Q::Fetch<'q>,
    filter: &'q F::Fetch<'w>,
    row: usize,
    len: usize,
}

impl<'q, Q: WorldQuery, F: QueryFilter> TableRows<'q, '_, Q, F> {
    fn next(&mut self, read: ChangeRead) -> Option<Q::Item<'q>> {
        while self.row < self.len {
            if self.row.is_multiple_of(CHANGE_CHUNK_ROWS) {
                let chunk = self.row / CHANGE_CHUNK_ROWS;
                if !F::matches_chunk(self.filter, chunk, read) {
                    self.row = self.row.saturating_add(CHANGE_CHUNK_ROWS).min(self.len);
                    continue;
                }
            }

            let row = self.row;
            self.row += 1;
            if !F::matches_row(self.filter, row, read) {
                continue;
            }
            let item = Q::fetch(&mut self.fetch, row);
            return Some(item);
        }
        None
    }
}
