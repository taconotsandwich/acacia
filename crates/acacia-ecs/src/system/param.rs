use std::any::TypeId;
use std::marker::PhantomData;

use crate::borrow::{Borrow, BorrowMut};
use crate::change_detection::ChangeCursor;
use crate::event::{Event, EventQueue};
use crate::query::access::Access;
use crate::resource::Resource;
use crate::world::World;
use crate::world_access::WorldAccess;

#[cfg(test)]
use crate::change_detection::{ChangeRead, CHANGE_CHUNK_ROWS};

/// Trait for types that can be extracted from a `World` as system parameters.
pub trait SystemParam {
    type State: Send + Sync + 'static;
    type Item<'w>: SystemParam<State = Self::State>;

    fn init_state(world: &mut World) -> Self::State;
    fn update_access(state: &Self::State, access: &mut Access);

    /// Extract the parameter from the world.
    fn get_param<'w>(state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w>;

    /// Flush any pending deferred operations (e.g. command queues) to the world.
    /// Returns true if any work was performed. Default: no-op.
    fn flush(_state: &mut Self::State, _world: &mut World) -> bool {
        false
    }

    fn advance_change_cursors(_state: &mut Self::State, _cursor: ChangeCursor) {}
}

#[forbid(unsafe_code)]
mod query;
pub use query::{Query, QueryParamState};

// ---------------------------------------------------------------------------
// Res<'w, R> -- shared resource reference
// ---------------------------------------------------------------------------

pub struct Res<'w, R: Resource> {
    value: Borrow<'w, R>,
}

impl<R: Resource> std::ops::Deref for Res<'_, R> {
    type Target = R;
    fn deref(&self) -> &R {
        &self.value
    }
}

pub struct ResState<R: Resource> {
    _marker: PhantomData<R>,
}

impl<R: Resource> SystemParam for Res<'_, R> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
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
    value: BorrowMut<'w, R>,
}

impl<R: Resource> std::ops::Deref for ResMut<'_, R> {
    type Target = R;
    fn deref(&self) -> &R {
        &self.value
    }
}

impl<R: Resource> std::ops::DerefMut for ResMut<'_, R> {
    fn deref_mut(&mut self) -> &mut R {
        &mut self.value
    }
}

pub struct ResMutState<R: Resource> {
    _marker: PhantomData<R>,
}

impl<R: Resource> SystemParam for ResMut<'_, R> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        let value = world
            .get_resource_mut::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", std::any::type_name::<R>()));
        ResMut { value }
    }
}

// ---------------------------------------------------------------------------
// Option<Res<'w, R>> -- optional shared resource reference
// ---------------------------------------------------------------------------

impl<R: Resource> SystemParam for Option<Res<'_, R>> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        world.get_resource::<R>().map(|value| Res { value })
    }
}

// ---------------------------------------------------------------------------
// Option<ResMut<'w, R>> -- optional exclusive resource reference
// ---------------------------------------------------------------------------

impl<R: Resource> SystemParam for Option<ResMut<'_, R>> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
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

impl SystemParam for Commands<'_> {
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

    fn get_param<'w>(state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        // SAFETY: `update_access` declares an entity allocator write, and this
        // function's caller guarantees that declared access is unaliased for `'w`.
        unsafe { Commands::new(&mut state.queue, world) }
    }

    fn flush(state: &mut Self::State, world: &mut World) -> bool {
        state.queue.apply(world)
    }
}

// ---------------------------------------------------------------------------
// EventWriter<E> -- sends events to the current frame's back buffer
// ---------------------------------------------------------------------------

pub struct EventWriter<'w, E: Event> {
    queue: BorrowMut<'w, EventQueue<E>>,
}

impl<E: Event> EventWriter<'_, E> {
    pub fn send(&mut self, event: E) {
        self.queue.send(event);
    }
}

pub struct EventWriterState<E: Event> {
    _marker: PhantomData<E>,
}

impl<E: Event + 'static> SystemParam for EventWriter<'_, E> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        EventWriter {
            queue: world.events().send_queue::<E>(),
        }
    }
}

// ---------------------------------------------------------------------------
// EventReader<'w, E> -- reads events from the current frame's front buffer
// ---------------------------------------------------------------------------

pub struct EventReader<'w, E: Event> {
    events: Option<Borrow<'w, [E]>>,
}

impl<E: Event> EventReader<'_, E> {
    pub fn read(&self) -> &[E] {
        self.events.as_deref().unwrap_or(&[])
    }
}

pub struct EventReaderState<E: Event> {
    _marker: PhantomData<E>,
}

/// Guards field-based auto-trait inference that manual auto-trait impls would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assertions<R: Resource, E: Event>() {
        assert_send_sync::<ResState<R>>();
        assert_send_sync::<ResMutState<R>>();
        assert_send_sync::<CommandsState>();
        assert_send_sync::<EventWriterState<E>>();
        assert_send_sync::<EventReaderState<E>>();
    }
};

impl<E: Event + 'static> SystemParam for EventReader<'_, E> {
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

    fn get_param<'w>(_state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        EventReader {
            events: world.events().read_queue::<E>(),
        }
    }
}

// ---------------------------------------------------------------------------
// Tuple impls for SystemParam (0..=12 elements)
// ---------------------------------------------------------------------------

impl SystemParam for () {
    type State = ();
    type Item<'w> = ();

    fn init_state(_world: &mut World) -> Self::State {}
    fn update_access(_state: &Self::State, _access: &mut Access) {}
    fn get_param<'w>(_state: &'w mut Self::State, _world: WorldAccess<'w>) -> Self::Item<'w> {}

    fn flush(_state: &mut Self::State, _world: &mut World) -> bool {
        false
    }
}

macro_rules! impl_system_param_tuple {
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        impl<$($name: SystemParam),+> SystemParam for ($($name,)+) {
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
            fn get_param<'w>(
                state: &'w mut Self::State,
                world: WorldAccess<'w>,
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
