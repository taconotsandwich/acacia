use std::any::{Any, TypeId};
use std::cell::UnsafeCell;
use std::collections::HashMap;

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

    /// Push an event to the back buffer.
    pub fn send(&mut self, event: E) {
        self.back.push(event);
    }

    /// Read events from the front buffer.
    pub fn read(&self) -> &[E] {
        &self.front
    }

    /// Swap buffers: front = back, clear old front (now back).
    pub fn swap(&mut self) {
        std::mem::swap(&mut self.front, &mut self.back);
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
/// Each queue is wrapped in `UnsafeCell` so that the parallel scheduler can
/// hand out references to different event types simultaneously.
pub struct Events {
    queues: HashMap<TypeId, UnsafeCell<Box<dyn ErasedEventQueue>>>,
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
        self.queues
            .entry(type_id)
            .or_insert_with(|| UnsafeCell::new(Box::new(EventQueue::<E>::new())));
    }

    /// Send an event. Panics if the event type was not registered.
    pub fn send<E: Event>(&mut self, event: E) {
        // SAFETY: we hold &mut self, so no other alias exists.
        unsafe { self.send_unchecked(event) }
    }

    /// Read events of the given type from the front buffer.
    pub fn read<E: Event>(&self) -> Option<&[E]> {
        // SAFETY: we hold &self, so no mutable alias exists.
        unsafe { self.read_unchecked::<E>() }
    }

    /// Send an event without requiring `&mut self`.
    ///
    /// # Safety
    ///
    /// The caller must ensure no other reference to this event type's queue exists.
    pub unsafe fn send_unchecked<E: Event>(&self, event: E) {
        let type_id = TypeId::of::<E>();
        let cell = self
            .queues
            .get(&type_id)
            .unwrap_or_else(|| panic!("event type {} not registered", std::any::type_name::<E>()));
        let queue = &mut *cell.get();
        queue
            .as_any_mut()
            .downcast_mut::<EventQueue<E>>()
            .expect("type mismatch")
            .send(event);
    }

    /// Read events without requiring exclusive access.
    ///
    /// # Safety
    ///
    /// The caller must ensure no mutable reference to this event type's queue exists.
    pub unsafe fn read_unchecked<E: Event>(&self) -> Option<&[E]> {
        let type_id = TypeId::of::<E>();
        self.queues.get(&type_id).map(|cell| {
            let queue = &*cell.get();
            queue
                .as_any()
                .downcast_ref::<EventQueue<E>>()
                .expect("type mismatch")
                .read()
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

/// Guards field-based auto-trait inference that a manual unsafe impl would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assertions() {
        assert_send_sync::<Events>();
    }
};

// SAFETY: All event queue values implement `Event: Send + Sync` and
// `ErasedEventQueue: Send + Sync`. The UnsafeCell is only accessed through
// methods that enforce aliasing rules.
unsafe impl Sync for Events {}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Damage(u32);
    impl Event for Damage {}

    #[derive(Debug, PartialEq)]
    struct Heal(u32);
    impl Event for Heal {}

    #[test]
    fn send_swap_read_cycle() {
        let mut events = Events::new();
        events.register::<Damage>();
        events.send(Damage(10));
        events.send(Damage(20));
        events.swap_all();
        let read = events.read::<Damage>().unwrap();
        assert_eq!(read, &[Damage(10), Damage(20)]);
    }

    #[test]
    fn double_buffer_events_gone_after_second_swap() {
        let mut events = Events::new();
        events.register::<Damage>();
        events.send(Damage(5));
        events.swap_all();
        assert_eq!(events.read::<Damage>().unwrap(), &[Damage(5)]);
        events.swap_all();
        assert!(events.read::<Damage>().unwrap().is_empty());
    }

    #[test]
    fn multiple_event_types_coexist() {
        let mut events = Events::new();
        events.register::<Damage>();
        events.register::<Heal>();
        events.send(Damage(30));
        events.send(Heal(15));
        events.swap_all();
        assert_eq!(events.read::<Damage>().unwrap(), &[Damage(30)]);
        assert_eq!(events.read::<Heal>().unwrap(), &[Heal(15)]);
    }

    #[test]
    fn empty_read_returns_empty_slice() {
        let mut events = Events::new();
        events.register::<Damage>();
        events.swap_all();
        assert!(events.read::<Damage>().unwrap().is_empty());
    }

    #[test]
    fn read_before_any_send_returns_empty() {
        let mut events = Events::new();
        events.register::<Damage>();
        assert!(events.read::<Damage>().unwrap().is_empty());
    }

    #[test]
    #[should_panic(expected = "not registered")]
    fn unregistered_event_send_panics() {
        let mut events = Events::new();
        events.send(Damage(1));
    }
}
