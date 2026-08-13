use std::marker::PhantomData;

use acacia_core::ArchetypeId;

use super::SystemParam;
use crate::archetype::Archetypes;
use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::query::access::Access;
use crate::query::fetch::{ReadOnlyWorldQuery, WorldQuery};
use crate::query::filter::QueryFilter;
use crate::query::iter::QueryIter;
use crate::query::state::QueryState;
use crate::world::World;
use crate::world_access::WorldAccess;

// ---------------------------------------------------------------------------
// Query<'w, Q, F> -- component query parameter
// ---------------------------------------------------------------------------

pub struct Query<'w, Q: WorldQuery, F: QueryFilter = ()> {
    world: WorldAccess<'w>,
    /// When running inside a system, this holds the cached list of matched
    /// archetype IDs from the system's `QueryState`. Ad-hoc queries created
    /// outside systems set this to `None` and scan active archetypes.
    matched_archetypes: Option<&'w [ArchetypeId]>,
    read: ChangeRead,
    write_cursor: ChangeCursor,
    _marker: PhantomData<(Q, F)>,
}

impl<'w, Q: WorldQuery, F: QueryFilter> Query<'w, Q, F> {
    /// Iterate over one matching table in parallel.
    ///
    /// # Safety
    ///
    /// The caller must ensure `table` matches both `Q` and `F`. For the duration
    /// of this call, it must grant the component access that `Q` and `F` report
    /// through `update_access` and prevent structural mutation of `table`.
    pub(super) unsafe fn par_iterate_table(
        table: &crate::archetype::ArchetypeTable,
        read: ChangeRead,
        write_cursor: ChangeCursor,
        f: &(impl Fn(Q::Item<'_>) + Send + Sync),
    ) {
        const MIN_BATCH_SIZE: usize = 64;
        let len = table.len();
        if len == 0 {
            return;
        }
        // SAFETY: this function's contract requires this specific table to
        // match `Q` and grants its fetch the declared access without structural
        // mutation for the duration of the parallel scope.
        let fetch = unsafe { Q::init_fetch(table, write_cursor) };
        let filter_fetch = F::init_fetch(table);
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
                let filter_ref = &filter_fetch;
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

    /// # Safety
    ///
    /// For the duration of this call, the caller must grant the component
    /// access that `Q` and `F` report through `update_access` and prevent
    /// structural mutation of `archetypes`. Every ID in `cached`, when
    /// provided, must refer to a table that matches both `Q` and `F`.
    unsafe fn par_iterate_matches(
        archetypes: &Archetypes,
        cached: Option<&[ArchetypeId]>,
        read: ChangeRead,
        write_cursor: ChangeCursor,
        f: &(impl Fn(Q::Item<'_>) + Send + Sync),
    ) {
        if let Some(cached) = cached.filter(|ids| !archetypes.should_scan_active(ids.len())) {
            for &id in cached {
                // SAFETY: the cached-ID contract guarantees this table matches;
                // the access and structural-exclusion guarantees are inherited
                // from the caller of `par_iterate_matches`.
                unsafe {
                    Self::par_iterate_table(archetypes.get(id), read, write_cursor, f);
                }
            }
            return;
        }

        for &id in archetypes.active_ids() {
            let table = archetypes.get(id);
            if Q::matches_archetype(table) && F::matches_archetype(table) {
                // SAFETY: both match predicates accepted this active table;
                // the caller of `par_iterate_matches` supplies the declared
                // access and prevents structural mutation.
                unsafe { Self::par_iterate_table(table, read, write_cursor, f) };
            }
        }
    }

    pub fn iter_mut<'q>(&'q mut self) -> QueryIter<'q, Q, F>
    where
        'w: 'q,
    {
        // SAFETY: the scheduler has verified that our access is non-conflicting.
        // &mut self guarantees no aliasing between mutable iterators created
        // from this query value.
        let archetypes = unsafe { self.world.archetypes() };
        let matched_archetypes = self.matched_archetypes.map(|ids| ids as &'q [ArchetypeId]);
        // SAFETY: this `Query` holds the scheduler-minted `WorldAccess` for
        // `Q` and `F`, `&mut self` excludes a second mutable iterator, and its
        // cached IDs were populated by `QueryState` match checks.
        unsafe { QueryIter::new(archetypes, matched_archetypes, self.read, self.write_cursor) }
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
    pub fn par_each_mut(&mut self, f: impl Fn(Q::Item<'_>) + Send + Sync) {
        // SAFETY: this Query was created only after its declared access was
        // granted, and `&mut self` prevents overlapping mutable iterations.
        let archetypes = unsafe { self.world.archetypes() };
        // SAFETY: this `Query`'s `WorldAccess` capability grants the declared
        // `Q` and `F` access and excludes structural changes; `&mut self`
        // prevents overlapping mutable runs of its `QueryState` matches.
        unsafe {
            Self::par_iterate_matches(
                archetypes,
                self.matched_archetypes,
                self.read,
                self.write_cursor,
                &f,
            );
        }
    }
}

impl<'w, Q: ReadOnlyWorldQuery, F: QueryFilter> Query<'w, Q, F> {
    pub fn iter(&self) -> QueryIter<'w, Q, F> {
        // SAFETY: the scheduler has verified that our access is non-conflicting.
        let archetypes = unsafe { self.world.archetypes() };
        // SAFETY: this `Query`'s scheduler-minted `WorldAccess` grants `Q` and
        // `F` their declared reads, `Q: ReadOnlyWorldQuery` prevents mutable
        // fetches, and `QueryState` checked every cached archetype ID.
        unsafe {
            QueryIter::new(
                archetypes,
                self.matched_archetypes,
                self.read,
                self.write_cursor,
            )
        }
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
    pub fn par_each(&self, f: impl Fn(Q::Item<'_>) + Send + Sync) {
        // SAFETY: this Query was created only after its declared read access
        // was granted, and `Q: ReadOnlyWorldQuery` yields no mutable references.
        let archetypes = unsafe { self.world.archetypes() };
        // SAFETY: this read-only `Query` retains its scheduler-issued
        // `WorldAccess` capability throughout the parallel scope, and its
        // cached tables came from `QueryState`'s `Q` and `F` match checks.
        unsafe {
            Self::par_iterate_matches(
                archetypes,
                self.matched_archetypes,
                self.read,
                self.write_cursor,
                &f,
            );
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

/// Guards field-based auto-trait inference that a manual unsafe impl would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assertions<Q: WorldQuery, F: QueryFilter>() {
        assert_send_sync::<QueryParamState<Q, F>>();
    }
};

// SAFETY: Query correctly reports component access via WorldQuery::update_access.
unsafe impl<Q: WorldQuery + 'static, F: QueryFilter + 'static> SystemParam for Query<'_, Q, F> {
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

    unsafe fn get_param<'w>(state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        // SAFETY: we only read archetypes metadata, no component data.
        state
            .query_state
            .update_archetypes(unsafe { world.archetypes() });
        let through = unsafe { world.change_cursor() };
        let read = ChangeRead::new(state.change_cursor.unwrap_or(ChangeCursor::START), through);
        let write_cursor = if state.writes_components {
            unsafe { world.next_change_cursor() }
        } else {
            ChangeCursor::START
        };
        Query {
            world,
            matched_archetypes: Some(state.query_state.matched_archetypes()),
            read,
            write_cursor,
            _marker: PhantomData,
        }
    }

    fn advance_change_cursors(state: &mut Self::State, cursor: ChangeCursor) {
        if let Some(change_cursor) = &mut state.change_cursor {
            *change_cursor = cursor;
        }
    }
}
