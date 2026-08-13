use std::marker::PhantomData;

use acacia_core::ArchetypeId;

use crate::archetype::Archetypes;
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
    current_filter: Option<F::Fetch<'w>>,
    row: usize,
    table_len: usize,
    _marker: PhantomData<(Q, F)>,
}

enum MatchSource<'w> {
    Cached(&'w [ArchetypeId]),
    ActiveScan { active_index: usize },
}

impl<'w, Q: WorldQuery, F: QueryFilter> QueryIter<'w, Q, F> {
    /// Create an iterator over matching archetype tables.
    ///
    /// # Safety
    ///
    /// For `'w`, the caller must grant the component access that `Q` and `F`
    /// report through `update_access` and prevent structural mutation of
    /// `archetypes`. Every ID in `matched_archetypes`, when provided, must refer
    /// to a table that matches both `Q` and `F`.
    pub(crate) unsafe fn new(
        archetypes: &'w Archetypes,
        matched_archetypes: Option<&'w [ArchetypeId]>,
        read: ChangeRead,
        write_cursor: ChangeCursor,
    ) -> Self {
        let mut access = Access::new();
        Q::update_access(&mut access);
        F::validate_query_access(&access);
        let mut filter_access = Access::new();
        F::update_access(&mut filter_access);
        access.merge(&filter_access);

        let matched = match matched_archetypes {
            Some(cached) if !archetypes.should_scan_active(cached.len()) => {
                MatchSource::Cached(cached)
            }
            _ => MatchSource::ActiveScan { active_index: 0 },
        };
        let mut iter = Self {
            archetypes,
            matched,
            read,
            write_cursor,
            arch_index: 0,
            current_fetch: None,
            current_filter: None,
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
                        self.current_filter = None;
                        return;
                    }
                    let id = ids[self.arch_index];
                    self.arch_index += 1;
                    self.archetypes.get(id)
                }
                MatchSource::ActiveScan { active_index } => loop {
                    let active = self.archetypes.active_ids();
                    if *active_index >= active.len() {
                        self.current_fetch = None;
                        self.current_filter = None;
                        return;
                    }
                    let id = active[*active_index];
                    *active_index += 1;
                    let t = self.archetypes.get(id);
                    if Q::matches_archetype(t) && F::matches_archetype(t) {
                        break t;
                    }
                },
            };

            if table.is_empty() {
                continue;
            }

            // SAFETY: cached IDs are required by `new` to match `Q` and `F`,
            // while active tables reach here only after both checks above; the
            // constructor's caller grants access and freezes the archetypes.
            let fetch = unsafe { Q::init_fetch(table, self.write_cursor) };
            let filter = F::init_fetch(table);
            self.current_fetch = Some(fetch);
            self.current_filter = Some(filter);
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
            let fetch = self.current_fetch.as_mut()?;
            let filter = self.current_filter.as_ref()?;

            while self.row < self.table_len {
                if self.row.is_multiple_of(CHANGE_CHUNK_ROWS) {
                    let chunk = self.row / CHANGE_CHUNK_ROWS;
                    if !F::matches_chunk(filter, chunk, self.read) {
                        self.row = self
                            .row
                            .saturating_add(CHANGE_CHUNK_ROWS)
                            .min(self.table_len);
                        continue;
                    }
                }

                let row = self.row;
                self.row += 1;
                if !F::matches_row(filter, row, self.read) {
                    continue;
                }
                let item = Q::fetch(fetch, row);
                return Some(item);
            }

            self.advance_to_next_table();
        }
    }
}
