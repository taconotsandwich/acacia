use acacia_core::__private::collections::HashMap;
use alloc::{boxed::Box, vec::Vec};
use core::any::{Any, TypeId};

use crate::borrow::{Borrow, BorrowCell, BorrowMut};

/// Marker trait for event types.
pub trait Event: Send + Sync + 'static {}

/// Double-buffered event queue for a single event type.
pub struct EventQueue<E: Event> {
    /// Front buffer: readers consume from here.
    front: Vec<E>,
    /// Back buffer: writers push here.
    back: Vec<E>,
}

impl<E: Event> EventQueue<E> {
    pub fn new() -> Self {
        Self {
            front: Vec::new(),
            back: Vec::new(),
        }
    }

    /// Provision both buffers so writers can append this many additional
    /// events before or after the next swap without growing their storage.
    pub fn reserve(&mut self, additional: usize) {
        self.front.reserve(additional);
        self.back.reserve(additional);
    }

    /// Push an event to the back buffer.
    pub fn send(&mut self, event: E) {
        self.back.push(event);
    }

    pub(crate) fn send_current(&mut self, event: E) {
        self.front.push(event);
    }

    /// Read events from the front buffer.
    pub fn read(&self) -> &[E] {
        &self.front
    }

    /// Swap buffers: front = back, clear old front (now back).
    pub fn swap(&mut self) {
        core::mem::swap(&mut self.front, &mut self.back);
        self.back.clear();
    }
}

impl<E: Event> Default for EventQueue<E> {
    fn default() -> Self {
        Self::new()
    }
}

/// Type-erased trait for swapping event queues.
trait ErasedEventQueue: Any + Send + Sync {
    fn swap(&mut self);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<E: Event> ErasedEventQueue for EventQueue<E> {
    fn swap(&mut self) {
        EventQueue::swap(self);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Collection of all event queues, keyed by event TypeId.
///
/// Each queue has an independent checked borrow so that the parallel scheduler
/// can project different event types simultaneously.
pub struct Events {
    queues: HashMap<TypeId, BorrowCell<Box<dyn ErasedEventQueue>>>,
}

impl Events {
    pub fn new() -> Self {
        Self {
            queues: HashMap::new(),
        }
    }

    /// Register a new event type. No-op if already registered.
    pub fn register<E: Event>(&mut self) {
        let type_id = TypeId::of::<E>();
        self.queues.entry(type_id).or_insert_with(|| {
            BorrowCell::new_named(
                Box::new(EventQueue::<E>::new()),
                core::any::type_name::<E>(),
            )
        });
    }

    /// Send an event. Panics if the event type was not registered.
    pub fn send<E: Event>(&mut self, event: E) {
        let type_id = TypeId::of::<E>();
        let queue = self
            .queues
            .get_mut(&type_id)
            .unwrap_or_else(|| panic!("event type {} not registered", core::any::type_name::<E>()))
            .get_mut();
        queue
            .as_any_mut()
            .downcast_mut::<EventQueue<E>>()
            .expect("type mismatch")
            .send(event);
    }

    /// Acquire a checked event writer without requiring `&mut self`.
    pub fn send_queue<E: Event>(&self) -> BorrowMut<'_, EventQueue<E>> {
        let type_id = TypeId::of::<E>();
        let cell = self
            .queues
            .get(&type_id)
            .unwrap_or_else(|| panic!("event type {} not registered", core::any::type_name::<E>()));
        BorrowMut::try_map(cell.borrow_mut(), |queue| {
            queue.as_any_mut().downcast_mut::<EventQueue<E>>()
        })
        .ok()
        .expect("type mismatch")
    }

    /// Acquire a checked event reader without requiring exclusive access.
    pub fn read_queue<E: Event>(&self) -> Option<Borrow<'_, [E]>> {
        let type_id = TypeId::of::<E>();
        self.queues
            .get(&type_id)
            .map(BorrowCell::borrow)
            .map(|queue| {
                Borrow::map(queue, |queue| {
                    queue
                        .as_any()
                        .downcast_ref::<EventQueue<E>>()
                        .expect("type mismatch")
                        .read()
                })
            })
    }

    /// Swap all event queues (front = back, clear old front).
    pub fn swap_all(&mut self) {
        for cell in self.queues.values_mut() {
            cell.get_mut().swap();
        }
    }
}

impl Default for Events {
    fn default() -> Self {
        Self::new()
    }
}

/// Guards field-based auto-trait inference that a hand-written `Send`/`Sync` impl would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assertions() {
        assert_send_sync::<Events>();
    }
};

#[cfg(test)]
#[path = "tests/event/mod.rs"]
mod tests;
