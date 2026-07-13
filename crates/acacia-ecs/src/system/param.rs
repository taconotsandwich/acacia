use std::any::TypeId;
use std::marker::PhantomData;

use acacia_core::ArchetypeId;

use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};
use crate::event::{Event, Events};
use crate::query::access::Access;
use crate::query::fetch::{ReadOnlyWorldQuery, WorldQuery};
use crate::query::filter::QueryFilter;
use crate::query::iter::QueryIter;
use crate::query::state::QueryState;
use crate::resource::Resource;
use crate::world::World;
use crate::world_cell::UnsafeWorldCell;

/// Trait for types that can be extracted from a `World` as system parameters.
///
/// # Safety
///
/// Implementors must correctly report their access via `update_access`. The
/// scheduler relies on this to prevent aliasing.
pub unsafe trait SystemParam {
    type State: Send + Sync + 'static;
    type Item<'w>: SystemParam<State = Self::State>;

    fn init_state(world: &mut World) -> Self::State;
    fn update_access(state: &Self::State, access: &mut Access);

    /// Extract the parameter from the world.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the access reported by `update_access` is
    /// not violated -- i.e. no concurrent aliasing reads/writes exist.
    unsafe fn get_param<'w>(
        state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w>;

    /// Flush any pending deferred operations (e.g. command queues) to the world.
    /// Returns true if any work was performed. Default: no-op.
    fn flush(_state: &mut Self::State, _world: &mut World) -> bool {
        false
    }

    fn advance_change_cursors(_state: &mut Self::State, _cursor: ChangeCursor) {}
}

// ---------------------------------------------------------------------------
// Query<'w, Q, F> -- component query parameter
// ---------------------------------------------------------------------------

pub struct Query<'w, Q: WorldQuery, F: QueryFilter = ()> {
    world: UnsafeWorldCell<'w>,
    /// When running inside a system, this holds the cached list of matched
    /// archetype IDs from the system's `QueryState`. Ad-hoc queries created
    /// outside systems set this to `None` and fall back to a full scan.
    matched_archetypes: Option<&'w [ArchetypeId]>,
    read: ChangeRead,
    write_cursor: ChangeCursor,
    _marker: PhantomData<(Q, F)>,
}

impl<'w, Q: WorldQuery, F: QueryFilter> Query<'w, Q, F> {
    fn par_iterate_table(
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
        let fetch = unsafe { Q::init_fetch(table, write_cursor) };
        let batch_size = MIN_BATCH_SIZE.max(len / rayon::current_num_threads());

        rayon::scope(|scope| {
            let mut start = 0;
            while start < len {
                let end = (start + batch_size).min(len);
                let batch_start = start;
                let batch_end = end;
                let fetch_ref = &fetch;
                let f_ref = &f;

                scope.spawn(move |_| {
                    let mut row = batch_start;
                    while row < batch_end {
                        let chunk = row / CHANGE_CHUNK_ROWS;
                        let chunk_end = ((chunk + 1) * CHANGE_CHUNK_ROWS).min(batch_end);

                        if F::matches_chunk(table, chunk, read) {
                            for candidate_row in row..chunk_end {
                                if !F::matches_row(table, candidate_row, read) {
                                    continue;
                                }
                                let item = unsafe { Q::fetch(fetch_ref, candidate_row) };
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

    pub fn iter_mut<'q>(&'q mut self) -> QueryIter<'q, Q, F>
    where
        'w: 'q,
    {
        // SAFETY: the scheduler has verified that our access is non-conflicting.
        // &mut self guarantees no aliasing between mutable iterators created
        // from this query value.
        let archetypes = unsafe { self.world.archetypes() };
        let matched_archetypes = self.matched_archetypes.map(|ids| ids as &'q [ArchetypeId]);
        QueryIter::new(archetypes, matched_archetypes, self.read, self.write_cursor)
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
        let archetypes = unsafe { self.world.archetypes() };

        if let Some(cached) = self.matched_archetypes {
            for &id in cached {
                let table = archetypes.get(id);
                Self::par_iterate_table(table, self.read, self.write_cursor, &f);
            }
        } else {
            for table in archetypes.tables_iter() {
                if !Q::matches_archetype(table) || !F::matches_archetype(table) {
                    continue;
                }
                Self::par_iterate_table(table, self.read, self.write_cursor, &f);
            }
        }
    }
}

impl<'w, Q: ReadOnlyWorldQuery, F: QueryFilter> Query<'w, Q, F> {
    pub fn iter(&self) -> QueryIter<'w, Q, F> {
        // SAFETY: the scheduler has verified that our access is non-conflicting.
        let archetypes = unsafe { self.world.archetypes() };
        QueryIter::new(
            archetypes,
            self.matched_archetypes,
            self.read,
            self.write_cursor,
        )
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
        let archetypes = unsafe { self.world.archetypes() };

        if let Some(cached) = self.matched_archetypes {
            for &id in cached {
                let table = archetypes.get(id);
                Self::par_iterate_table(table, self.read, self.write_cursor, &f);
            }
        } else {
            for table in archetypes.tables_iter() {
                if !Q::matches_archetype(table) || !F::matches_archetype(table) {
                    continue;
                }
                Self::par_iterate_table(table, self.read, self.write_cursor, &f);
            }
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

// SAFETY: QueryParamState only contains QueryState and copyable scalar state.
unsafe impl<Q: WorldQuery, F: QueryFilter> Send for QueryParamState<Q, F> {}
unsafe impl<Q: WorldQuery, F: QueryFilter> Sync for QueryParamState<Q, F> {}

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

    unsafe fn get_param<'w>(
        state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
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

// ---------------------------------------------------------------------------
// Res<'w, R> -- shared resource reference
// ---------------------------------------------------------------------------

pub struct Res<'w, R: Resource> {
    value: &'w R,
}

impl<R: Resource> std::ops::Deref for Res<'_, R> {
    type Target = R;
    fn deref(&self) -> &R {
        self.value
    }
}

pub struct ResState<R: Resource> {
    _marker: PhantomData<R>,
}

unsafe impl<R: Resource> Send for ResState<R> {}
unsafe impl<R: Resource> Sync for ResState<R> {}

// SAFETY: Res reports a resource read.
unsafe impl<R: Resource> SystemParam for Res<'_, R> {
    type State = ResState<R>;
    type Item<'w> = Res<'w, R>;

    fn init_state(_world: &mut World) -> Self::State {
        ResState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_resource_read(TypeId::of::<R>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        let value = world
            .get_resource::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", std::any::type_name::<R>()));
        Res { value }
    }
}

// ---------------------------------------------------------------------------
// ResMut<'w, R> -- exclusive resource reference
// ---------------------------------------------------------------------------

pub struct ResMut<'w, R: Resource> {
    value: &'w mut R,
}

impl<R: Resource> std::ops::Deref for ResMut<'_, R> {
    type Target = R;
    fn deref(&self) -> &R {
        self.value
    }
}

impl<R: Resource> std::ops::DerefMut for ResMut<'_, R> {
    fn deref_mut(&mut self) -> &mut R {
        self.value
    }
}

pub struct ResMutState<R: Resource> {
    _marker: PhantomData<R>,
}

unsafe impl<R: Resource> Send for ResMutState<R> {}
unsafe impl<R: Resource> Sync for ResMutState<R> {}

// SAFETY: ResMut reports a resource write.
unsafe impl<R: Resource> SystemParam for ResMut<'_, R> {
    type State = ResMutState<R>;
    type Item<'w> = ResMut<'w, R>;

    fn init_state(_world: &mut World) -> Self::State {
        ResMutState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_resource_write(TypeId::of::<R>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        let value = world
            .get_resource_mut::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", std::any::type_name::<R>()));
        ResMut { value }
    }
}

// ---------------------------------------------------------------------------
// Option<Res<'w, R>> -- optional shared resource reference
// ---------------------------------------------------------------------------

// SAFETY: reports the same resource read as Res<R> so the scheduler prevents
// aliasing. Returns None instead of panicking when the resource is absent.
unsafe impl<R: Resource> SystemParam for Option<Res<'_, R>> {
    type State = ResState<R>;
    type Item<'w> = Option<Res<'w, R>>;

    fn init_state(_world: &mut World) -> Self::State {
        ResState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_resource_read(TypeId::of::<R>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        world.get_resource::<R>().map(|value| Res { value })
    }
}

// ---------------------------------------------------------------------------
// Option<ResMut<'w, R>> -- optional exclusive resource reference
// ---------------------------------------------------------------------------

// SAFETY: reports the same resource write as ResMut<R> so the scheduler
// prevents aliasing. Returns None instead of panicking when absent.
unsafe impl<R: Resource> SystemParam for Option<ResMut<'_, R>> {
    type State = ResMutState<R>;
    type Item<'w> = Option<ResMut<'w, R>>;

    fn init_state(_world: &mut World) -> Self::State {
        ResMutState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_resource_write(TypeId::of::<R>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        world.get_resource_mut::<R>().map(|value| ResMut { value })
    }
}

// ---------------------------------------------------------------------------
// Commands -- deferred world mutations
// ---------------------------------------------------------------------------

use crate::command::CommandQueue;
use crate::command::Commands;

pub struct CommandsState {
    pub(crate) queue: CommandQueue,
}

// SAFETY: CommandsState is only accessed by one system at a time.
unsafe impl Send for CommandsState {}
unsafe impl Sync for CommandsState {}

// SAFETY: Commands declares entity allocator and structural allocation write
// access for immediate entity reservations. Deferred structural writes are only
// applied during flush.
unsafe impl SystemParam for Commands<'_> {
    type State = CommandsState;
    type Item<'w> = Commands<'w>;

    fn init_state(_world: &mut World) -> Self::State {
        CommandsState {
            queue: CommandQueue::new(),
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_entity_allocator_write();
        access.add_world_structural_allocation_write();
    }

    unsafe fn get_param<'w>(
        state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        Commands::new(&mut state.queue, world)
    }

    fn flush(state: &mut Self::State, world: &mut World) -> bool {
        state.queue.apply(world)
    }
}

// ---------------------------------------------------------------------------
// EventWriter<E> -- sends events to the current frame's back buffer
// ---------------------------------------------------------------------------

pub struct EventWriter<'w, E: Event> {
    events: &'w Events,
    _marker: PhantomData<E>,
}

impl<E: Event> EventWriter<'_, E> {
    pub fn send(&mut self, event: E) {
        // SAFETY: EventWriter declares a write to event type E, so the
        // scheduler prevents concurrent readers or writers for this event type.
        unsafe { self.events.send_unchecked::<E>(event) };
    }
}

pub struct EventWriterState<E: Event> {
    _marker: PhantomData<E>,
}

unsafe impl<E: Event> Send for EventWriterState<E> {}
unsafe impl<E: Event> Sync for EventWriterState<E> {}

// SAFETY: EventWriter reports an event write for conflict tracking.
unsafe impl<E: Event + 'static> SystemParam for EventWriter<'_, E> {
    type State = EventWriterState<E>;
    type Item<'w> = EventWriter<'w, E>;

    fn init_state(_world: &mut World) -> Self::State {
        EventWriterState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_event_write(TypeId::of::<E>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        EventWriter {
            events: world.events(),
            _marker: PhantomData,
        }
    }
}

// ---------------------------------------------------------------------------
// EventReader<'w, E> -- reads events from the current frame's front buffer
// ---------------------------------------------------------------------------

pub struct EventReader<'w, E: Event> {
    events: &'w Events,
    _marker: PhantomData<E>,
}

impl<E: Event> EventReader<'_, E> {
    pub fn read(&self) -> &[E] {
        self.events.read::<E>().unwrap_or(&[])
    }
}

pub struct EventReaderState<E: Event> {
    _marker: PhantomData<E>,
}

unsafe impl<E: Event> Send for EventReaderState<E> {}
unsafe impl<E: Event> Sync for EventReaderState<E> {}

// SAFETY: EventReader reports an event read for conflict tracking.
unsafe impl<E: Event + 'static> SystemParam for EventReader<'_, E> {
    type State = EventReaderState<E>;
    type Item<'w> = EventReader<'w, E>;

    fn init_state(_world: &mut World) -> Self::State {
        EventReaderState {
            _marker: PhantomData,
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_event_read(TypeId::of::<E>());
    }

    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
        EventReader {
            events: world.events(),
            _marker: PhantomData,
        }
    }
}

// ---------------------------------------------------------------------------
// Tuple impls for SystemParam (0..=12 elements)
// ---------------------------------------------------------------------------

// SAFETY: no access.
unsafe impl SystemParam for () {
    type State = ();
    type Item<'w> = ();

    fn init_state(_world: &mut World) -> Self::State {}
    fn update_access(_state: &Self::State, _access: &mut Access) {}
    unsafe fn get_param<'w>(
        _state: &'w mut Self::State,
        _world: UnsafeWorldCell<'w>,
    ) -> Self::Item<'w> {
    }

    fn flush(_state: &mut Self::State, _world: &mut World) -> bool {
        false
    }
}

macro_rules! impl_system_param_tuple {
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        // SAFETY: each sub-param reports its access; the tuple aggregates all of them.
        // init_state validates that no two params conflict.
        unsafe impl<$($name: SystemParam),+> SystemParam for ($($name,)+) {
            type State = ($($name::State,)+);
            type Item<'w> = ($($name::Item<'w>,)+);

            fn init_state(world: &mut World) -> Self::State {
                let state = ($($name::init_state(world),)+);
                let ($($name,)+) = &state;
                let mut accumulated = Access::new();
                $(
                    {
                        let mut param_access = Access::new();
                        $name::update_access($name, &mut param_access);
                        assert!(
                            !accumulated.conflicts_with(&param_access),
                            "system parameter conflict detected: {} conflicts with a preceding parameter",
                            std::any::type_name::<$name>(),
                        );
                        accumulated.merge(&param_access);
                    }
                )+
                state
            }

            fn update_access(state: &Self::State, access: &mut Access) {
                let ($($name,)+) = state;
                $($name::update_access($name, access);)+
            }

            #[allow(clippy::unused_unit)]
            unsafe fn get_param<'w>(
                state: &'w mut Self::State,
                world: UnsafeWorldCell<'w>,
            ) -> Self::Item<'w> {
                let ($($name,)+) = state;
                ($($name::get_param($name, world),)+)
            }

            fn flush(state: &mut Self::State, world: &mut World) -> bool {
                let ($($name,)+) = state;
                let mut any = false;
                $(if $name::flush($name, world) { any = true; })+
                any
            }

            fn advance_change_cursors(state: &mut Self::State, cursor: ChangeCursor) {
                let ($($name,)+) = state;
                $($name::advance_change_cursors($name, cursor);)+
            }
        }
    };
}

impl_system_param_tuple!(P0);
impl_system_param_tuple!(P0, P1);
impl_system_param_tuple!(P0, P1, P2);
impl_system_param_tuple!(P0, P1, P2, P3);
impl_system_param_tuple!(P0, P1, P2, P3, P4);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6, P7);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6, P7, P8);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10);
impl_system_param_tuple!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10, P11);

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acacia_core::Entity;

    use super::*;
    use crate::archetype::ArchetypeTable;
    use crate::component::Health;
    use crate::query::filter::{Changed, QueryFilter};

    static PARALLEL_ROW_CHECKS: AtomicUsize = AtomicUsize::new(0);

    struct ParallelCountingChangedHealth;

    unsafe impl QueryFilter for ParallelCountingChangedHealth {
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
            PARALLEL_ROW_CHECKS.fetch_add(1, Ordering::SeqCst);
            <Changed<Health> as QueryFilter>::matches_row(table, row, read)
        }
    }

    #[test]
    fn commands_declares_entity_allocator_write_access() {
        let state = CommandsState {
            queue: CommandQueue::new(),
        };
        let mut access = Access::new();
        <Commands<'_> as SystemParam>::update_access(&state, &mut access);
        assert!(access.writes_entity_allocator());
    }

    #[test]
    fn commands_declares_world_structural_allocation_write_access() {
        let state = CommandsState {
            queue: CommandQueue::new(),
        };
        let mut access = Access::new();
        <Commands<'_> as SystemParam>::update_access(&state, &mut access);
        assert!(access.writes_world_structural_allocation());
    }

    #[test]
    fn ordinary_queries_do_not_allocate_change_readers() {
        let mut world = World::new();
        world.register_component::<Health>("Health");

        let read_state = <Query<'_, &Health> as SystemParam>::init_state(&mut world);
        let write_state = <Query<'_, &mut Health> as SystemParam>::init_state(&mut world);

        assert!(read_state.change_cursor.is_none());
        assert!(write_state.change_cursor.is_none());
    }

    #[test]
    fn change_filtered_queries_allocate_independent_readers() {
        let mut world = World::new();
        world.register_component::<Health>("Health");

        let first = <Query<'_, &Health, Changed<Health>> as SystemParam>::init_state(&mut world);
        let second = <Query<'_, &Health, Changed<Health>> as SystemParam>::init_state(&mut world);

        assert_eq!(first.change_cursor, Some(world.change_cursor()));
        assert_eq!(second.change_cursor, Some(world.change_cursor()));
    }

    #[test]
    fn parallel_change_filter_skips_clean_chunks_before_row_checks() {
        let mut world = World::new();
        let mut entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 3);
        for hp in 0..(CHANGE_CHUNK_ROWS * 3) {
            let entity = world.spawn();
            world.insert(entity, Health { hp: hp as u32 });
            entities.push(entity);
        }

        let after = world.change_cursor();
        let changed_entity = entities[CHANGE_CHUNK_ROWS + 6];
        world
            .get_component_mut::<Health>(changed_entity)
            .unwrap()
            .hp += 1;
        let read = ChangeRead::new(after, world.change_cursor());
        let table = world
            .archetypes()
            .tables_iter()
            .find(|table| {
                <Changed<Health> as QueryFilter>::matches_archetype(table) && !table.is_empty()
            })
            .unwrap();

        PARALLEL_ROW_CHECKS.store(0, Ordering::SeqCst);
        let visited = AtomicUsize::new(0);
        Query::<'_, Entity, ParallelCountingChangedHealth>::par_iterate_table(
            table,
            read,
            ChangeCursor::START,
            &|entity| {
                assert_eq!(entity, changed_entity);
                visited.fetch_add(1, Ordering::SeqCst);
            },
        );

        assert_eq!(visited.load(Ordering::SeqCst), 1);
        assert_eq!(
            PARALLEL_ROW_CHECKS.load(Ordering::SeqCst),
            CHANGE_CHUNK_ROWS
        );
    }
}
