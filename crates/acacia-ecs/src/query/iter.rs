use std::marker::PhantomData;

use acacia_core::ArchetypeId;

use crate::archetype::{ArchetypeTable, Archetypes};
use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::query::access::Access;

use super::fetch::WorldQuery;
use super::filter::QueryFilter;

pub struct QueryIter<'w, Q: WorldQuery, F: QueryFilter = ()> {
    archetypes: &'w Archetypes,
    matched: MatchSource<'w>,
    read: ChangeRead,
    write_cursor: ChangeCursor,
    arch_index: usize,
    current_fetch: Option<Q::Fetch<'w>>,
    current_table: Option<&'w ArchetypeTable>,
    row: usize,
    table_len: usize,
    _marker: PhantomData<(Q, F)>,
}

enum MatchSource<'w> {
    Cached(&'w [ArchetypeId]),
    FullScan { table_index: usize },
}

impl<'w, Q: WorldQuery, F: QueryFilter> QueryIter<'w, Q, F> {
    pub(crate) fn new(
        archetypes: &'w Archetypes,
        matched_archetypes: Option<&'w [ArchetypeId]>,
        read: ChangeRead,
        write_cursor: ChangeCursor,
    ) -> Self {
        let mut access = Access::new();
        Q::update_access(&mut access);
        let mut filter_access = Access::new();
        F::update_access(&mut filter_access);
        access.merge(&filter_access);

        let matched = match matched_archetypes {
            Some(cached) => MatchSource::Cached(cached),
            None => MatchSource::FullScan { table_index: 0 },
        };
        let mut iter = Self {
            archetypes,
            matched,
            read,
            write_cursor,
            arch_index: 0,
            current_fetch: None,
            current_table: None,
            row: 0,
            table_len: 0,
            _marker: PhantomData,
        };
        iter.advance_to_next_table();
        iter
    }

    fn advance_to_next_table(&mut self) {
        loop {
            let table = match &mut self.matched {
                MatchSource::Cached(ids) => {
                    if self.arch_index >= ids.len() {
                        self.current_fetch = None;
                        self.current_table = None;
                        return;
                    }
                    let id = ids[self.arch_index];
                    self.arch_index += 1;
                    self.archetypes.get(id)
                }
                MatchSource::FullScan { table_index } => loop {
                    if *table_index >= self.archetypes.len() {
                        self.current_fetch = None;
                        self.current_table = None;
                        return;
                    }
                    let idx = *table_index;
                    *table_index += 1;
                    let t = &self.archetypes.tables_slice()[idx];
                    if Q::matches_archetype(t) && F::matches_archetype(t) {
                        break t;
                    }
                },
            };

            if table.is_empty() {
                continue;
            }

            let fetch = unsafe { Q::init_fetch(table, self.write_cursor) };
            self.current_fetch = Some(fetch);
            self.current_table = Some(table);
            self.row = 0;
            self.table_len = table.len();
            return;
        }
    }
}

impl<'w, Q: WorldQuery, F: QueryFilter> Iterator for QueryIter<'w, Q, F> {
    type Item = Q::Item<'w>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let fetch = self.current_fetch.as_ref()?;
            let table = self.current_table?;

            while self.row < self.table_len {
                if self.row.is_multiple_of(CHANGE_CHUNK_ROWS) {
                    let chunk = self.row / CHANGE_CHUNK_ROWS;
                    if !F::matches_chunk(table, chunk, self.read) {
                        self.row = self
                            .row
                            .saturating_add(CHANGE_CHUNK_ROWS)
                            .min(self.table_len);
                        continue;
                    }
                }

                let row = self.row;
                self.row += 1;
                if !F::matches_row(table, row, self.read) {
                    continue;
                }
                let item = unsafe { Q::fetch(fetch, row) };
                return Some(item);
            }

            self.advance_to_next_table();
        }
    }
}
