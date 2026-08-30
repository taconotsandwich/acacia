use alloc::vec::Vec;

use acacia_core::ArchetypeId;

use super::SystemParam;
use crate::archetype::Archetypes;
use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::query::access::Access;
use crate::query::fetch::{ReadOnlyWorldQuery, WorldQuery};
use crate::query::filter::QueryFilter;
use crate::query::iter::{acquire_matched, QueryIter, QueryIterMut, TableGuard};
use crate::query::state::QueryState;
use crate::world::World;
use crate::world_access::WorldAccess;

// ---------------------------------------------------------------------------
// Query<'w, Q, F> -- component query parameter
// ---------------------------------------------------------------------------

pub struct Query<'w, Q: WorldQuery, F: QueryFilter = ()> {
    tables: Vec<TableGuard<'w, Q, F>>,
    read: ChangeRead,
}

impl<'w, Q: WorldQuery, F: QueryFilter> Query<'w, Q, F> {
    pub(crate) fn acquire(
        archetypes: &'w Archetypes,
        cached: Option<&[ArchetypeId]>,
        read: ChangeRead,
        write_cursor: ChangeCursor,
    ) -> Self {
        Self {
            tables: acquire_matched(archetypes, cached, write_cursor),
            read,
        }
    }

    /// Iterate over one matching table in parallel.
    #[cfg(feature = "parallel")]
    pub(super) fn par_iterate_table<'q>(
        fetch: Q::Fetch<'q>,
        filter: &F::Fetch<'_>,
        len: usize,
        read: ChangeRead,
        f: &(impl Fn(Q::Item<'_>) + Send + Sync),
    ) {
        const MIN_BATCH_SIZE: usize = 64;
        if len == 0 {
            return;
        }
        let batch_size = MIN_BATCH_SIZE.max(len / rayon::current_num_threads());

        rayon::scope(|scope| {
            let mut remaining_fetch = Some(fetch);
            let mut start = 0;
            while start < len {
                let end = (start + batch_size).min(len);
                let batch_start = start;
                let batch_end = end;
                let (batch_fetch, rest) = Q::split_fetch(
                    remaining_fetch
                        .take()
                        .expect("parallel query fetch was already consumed"),
                    batch_end - batch_start,
                );
                remaining_fetch = Some(rest);
                let filter_ref = filter;
                let f_ref = &f;

                scope.spawn(move |_| {
                    let mut batch_fetch = batch_fetch;
                    let mut row = batch_start;
                    while row < batch_end {
                        let chunk = row / CHANGE_CHUNK_ROWS;
                        let chunk_end = ((chunk + 1) * CHANGE_CHUNK_ROWS).min(batch_end);

                        if F::matches_chunk(filter_ref, chunk, read) {
                            for candidate_row in row..chunk_end {
                                if !F::matches_row(filter_ref, candidate_row, read) {
                                    continue;
                                }
                                let item = Q::fetch(&mut batch_fetch, candidate_row);
                                f_ref(item);
                            }
                        }

                        row = chunk_end;
                    }
                });

                start = end;
            }
        });
    }

    /// Iterate over one matching table in order on the calling context.
    #[cfg(not(feature = "parallel"))]
    pub(super) fn par_iterate_table<'q>(
        mut fetch: Q::Fetch<'q>,
        filter: &F::Fetch<'_>,
        len: usize,
        read: ChangeRead,
        f: &(impl Fn(Q::Item<'_>) + Send + Sync),
    ) {
        let mut row = 0;
        while row < len {
            let chunk = row / CHANGE_CHUNK_ROWS;
            let chunk_end = ((chunk + 1) * CHANGE_CHUNK_ROWS).min(len);

            if F::matches_chunk(filter, chunk, read) {
                for candidate_row in row..chunk_end {
                    if F::matches_row(filter, candidate_row, read) {
                        f(Q::fetch(&mut fetch, candidate_row));
                    }
                }
            }

            row = chunk_end;
        }
    }

    pub fn iter_mut(&mut self) -> QueryIterMut<'_, 'w, Q, F> {
        QueryIterMut::new(&mut self.tables, self.read)
    }

    /// Iterate over all matching entities with exclusive query access.
    pub fn each_mut(&mut self, mut f: impl FnMut(Q::Item<'_>)) {
        for item in self.iter_mut() {
            f(item);
        }
    }

    /// Iterate over all matching entities in parallel using rayon.
    ///
    /// Mutable queries require `&mut self` so callers cannot create multiple
    /// overlapping iterators from the same query parameter. Rows are split into
    /// disjoint batches before `Q::fetch` is called.
    /// Without the `parallel` feature rows are visited in order on the calling context.
    pub fn par_each_mut(&mut self, f: impl Fn(Q::Item<'_>) + Send + Sync) {
        for table in &mut self.tables {
            let TableGuard { guard, filter, len } = table;
            let fetch = Q::fetch_mut(guard);
            Self::par_iterate_table(fetch, filter, *len, self.read, &f);
        }
    }
}

impl<'w, Q: ReadOnlyWorldQuery, F: QueryFilter> Query<'w, Q, F> {
    pub fn iter(&self) -> QueryIter<'_, 'w, Q, F> {
        QueryIter::new(&self.tables, self.read)
    }

    /// Iterate over all matching entities, calling `f` for each.
    pub fn each(&self, mut f: impl FnMut(Q::Item<'_>)) {
        for item in self.iter() {
            f(item);
        }
    }

    /// Iterate over all matching entities in parallel using rayon.
    ///
    /// The closure takes `Fn` (not `FnMut`) because it may be called from
    /// multiple threads simultaneously. For accumulation patterns, use atomics
    /// or thread-local state.
    ///
    /// Rows are split into batches of at least `MIN_BATCH_SIZE` for efficient
    /// work distribution.
    /// Without the `parallel` feature rows are visited in order on the calling context.
    pub fn par_each(&self, f: impl Fn(Q::Item<'_>) + Send + Sync) {
        for table in &self.tables {
            let fetch = Q::fetch_shared(&table.guard);
            Self::par_iterate_table(fetch, &table.filter, table.len, self.read, &f);
        }
    }
}

/// State for a Query system param: caches matched archetypes and, only for
/// change filters, an independent observation cursor.
pub struct QueryParamState<Q: WorldQuery, F: QueryFilter> {
    pub query_state: QueryState<Q, F>,
    pub change_cursor: Option<ChangeCursor>,
    pub writes_components: bool,
}

/// Guards field-based auto-trait inference that a manual auto-trait impl would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assertions<Q: WorldQuery, F: QueryFilter>() {
        assert_send_sync::<QueryParamState<Q, F>>();
    }
};

impl<Q: WorldQuery + 'static, F: QueryFilter + 'static> SystemParam for Query<'_, Q, F> {
    type State = QueryParamState<Q, F>;
    type Item<'w> = Query<'w, Q, F>;

    fn init_state(world: &mut World) -> Self::State {
        let mut access = Access::new();
        Q::update_access(&mut access);
        QueryParamState {
            query_state: QueryState::new(world),
            change_cursor: F::tracks_changes().then(|| world.change_cursor()),
            writes_components: !access.component_writes().is_empty(),
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        Q::update_access(access);
        let mut filter_access = Access::new();
        F::update_access(&mut filter_access);
        access.merge(&filter_access);
    }

    fn get_param<'w>(state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        state.query_state.update_archetypes(world.archetypes());
        let through = world.change_cursor();
        let read = ChangeRead::new(state.change_cursor.unwrap_or(ChangeCursor::START), through);
        let write_cursor = if state.writes_components {
            world.next_change_cursor()
        } else {
            ChangeCursor::START
        };
        Query::acquire(
            world.archetypes(),
            Some(state.query_state.matched_archetypes()),
            read,
            write_cursor,
        )
    }

    fn advance_change_cursors(state: &mut Self::State, cursor: ChangeCursor) {
        if let Some(change_cursor) = &mut state.change_cursor {
            *change_cursor = cursor;
        }
    }
}
