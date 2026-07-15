use std::any::TypeId;
use std::marker::PhantomData;

use crate::change_detection::ChangeCursor;
use crate::event::{Event, Events};
use crate::query::access::Access;
use crate::resource::Resource;
use crate::world::World;
use crate::world_cell::UnsafeWorldCell;

#[cfg(test)]
use crate::change_detection::{ChangeRead, CHANGE_CHUNK_ROWS};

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

mod query;
pub use query::{Query, QueryParamState};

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
#[path = "param/tests.rs"]
mod tests;
