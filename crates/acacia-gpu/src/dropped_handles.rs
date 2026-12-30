use std::sync::{Arc, Mutex, PoisonError, Weak};

use acacia_rhi::Handle;

type DroppedQueue<T> = Mutex<Vec<Handle<T>>>;

/// Handles of registry entries whose owner was dropped where it could not
/// reach the registry, such as a Rust script's compute shader going out of
/// scope or a C# finalizer running off the main thread. The owner pushes its
/// handle as it drops, and a system in the host destroys the entries.
///
/// Clones share one list, so a registry hands a clone to each owner it lends
/// an entry to.
pub struct DroppedHandles<T> {
    handles: Arc<DroppedQueue<T>>,
}

impl<T> DroppedHandles<T> {
    pub fn new() -> Self {
        Self {
            handles: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Record that the owner of `handle` was dropped.
    pub fn push(&self, handle: Handle<T>) {
        self.handles.lock().unwrap_or_else(PoisonError::into_inner).push(handle);
    }

    /// Whether no dropped handles are queued.
    pub fn is_empty(&self) -> bool {
        self.handles.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// The handles dropped since the last call, oldest first.
    pub fn take(&self) -> Vec<Handle<T>> {
        std::mem::take(&mut *self.handles.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl<T> Clone for DroppedHandles<T> {
    fn clone(&self) -> Self {
        Self {
            handles: Arc::clone(&self.handles),
        }
    }
}

impl<T> Default for DroppedHandles<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of routing an off-thread handle destruction through a
/// [`FinalizerRouter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalizeOutcome {
    /// Handle was queued on its owning registry's [`DroppedHandles`] list.
    Queued,
    /// The registry that issued this handle's salt has already been dropped.
    WorldDropped,
    /// Handle carries no salt issued by this router.
    Unknown,
}

struct FinalizerRouterState<T> {
    slots: Vec<Option<Weak<DroppedQueue<T>>>>,
    next_recycle: usize,
}

/// Process-local router mapping a 16-bit registry salt encoded in the upper
/// bits of a handle's generation to that registry's [`DroppedHandles`] queue.
///
/// Each live registry claims a non-zero salt `1..=u16::MAX` and bounds its
/// `SlotTable` generations to `(salt << 16) | 1 ..= (salt << 16) | 0xFFFF`.
/// Main-thread destruction touches no global state; off-thread C# finalizers
/// (which have no thread-local world bound) look up the salt, drop the router
/// lock before pushing onto the registry's queue, and leave unrelated worlds
/// untouched.
pub struct FinalizerRouter<T> {
    state: Mutex<FinalizerRouterState<T>>,
    max_salts: u16,
}

impl<T> FinalizerRouter<T> {
    /// Create an empty router with the full 16-bit salt space (`1..=u16::MAX`).
    #[must_use]
    pub const fn new() -> Self {
        Self::with_max_salts(u16::MAX)
    }

    const fn with_max_salts(max_salts: u16) -> Self {
        assert!(max_salts >= 1, "finalizer router needs at least one salt");
        Self {
            state: Mutex::new(FinalizerRouterState {
                slots: Vec::new(),
                next_recycle: 0,
            }),
            max_salts,
        }
    }

    /// Register a registry instance and return its guarded dropped-handle
    /// queue alongside its inclusive `(initial_generation, max_generation)`
    /// range.
    pub fn register(&'static self) -> (RegisteredDroppedHandles<T>, u32, u32) {
        let dropped = DroppedHandles::new();
        let weak = Arc::downgrade(&dropped.handles);
        let salt = self.claim_salt(weak);
        let (first_gen, last_gen) = generation_range_for_salt(salt);
        (
            RegisteredDroppedHandles {
                router: self,
                salt,
                dropped,
            },
            first_gen,
            last_gen,
        )
    }

    /// Queue `handle` onto the registry whose salt matches its generation's
    /// upper 16 bits.
    pub fn queue_drop(&self, handle: Handle<T>) -> FinalizeOutcome {
        let salt = salt_of_generation(handle.generation());
        if salt == 0 {
            return FinalizeOutcome::Unknown;
        }
        let index = usize::from(salt - 1);
        // Drop the router lock before locking the target queue (flat lock order).
        let target = {
            let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(slot) = state.slots.get(index) else {
                return FinalizeOutcome::Unknown;
            };
            slot.as_ref().and_then(Weak::upgrade)
        };
        let Some(handles) = target else {
            return FinalizeOutcome::WorldDropped;
        };
        handles.lock().unwrap_or_else(PoisonError::into_inner).push(handle);
        FinalizeOutcome::Queued
    }

    fn claim_salt(&self, weak: Weak<DroppedQueue<T>>) -> u16 {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let cap = usize::from(self.max_salts);
        if state.slots.len() < cap {
            state.slots.push(Some(weak));
            return state.slots.len() as u16;
        }
        let len = state.slots.len();
        for offset in 0..len {
            let index = (state.next_recycle + offset) % len;
            let free = match &state.slots[index] {
                None => true,
                Some(existing) => existing.strong_count() == 0,
            };
            if free {
                state.slots[index] = Some(weak);
                state.next_recycle = (index + 1) % len;
                return (index + 1) as u16;
            }
        }
        // All 65,535 salts are simultaneously live: fall back to salt 0 so
        // creation never panics; off-thread finalization reports Unknown.
        0
    }

    fn unregister(&self, salt: u16, dropped: &DroppedHandles<T>) {
        if salt == 0 {
            return;
        }
        let index = usize::from(salt - 1);
        let expected = Arc::downgrade(&dropped.handles);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = state.slots.get_mut(index)
            && slot.as_ref().is_some_and(|existing| Weak::ptr_eq(existing, &expected))
        {
            *slot = None;
        }
    }
}

impl<T> Default for FinalizerRouter<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// A [`DroppedHandles`] queue registered with a [`FinalizerRouter`]. Dropping
/// it unregisters its salt immediately so late finalizers see
/// [`FinalizeOutcome::WorldDropped`].
pub struct RegisteredDroppedHandles<T: 'static> {
    router: &'static FinalizerRouter<T>,
    salt: u16,
    dropped: DroppedHandles<T>,
}

impl<T: 'static> RegisteredDroppedHandles<T> {
    /// Clone the underlying dropped-handle queue for script owners.
    pub fn handles(&self) -> DroppedHandles<T> {
        self.dropped.clone()
    }

    /// Take all dropped handles queued since the last drain, oldest first.
    pub fn take(&self) -> Vec<Handle<T>> {
        self.dropped.take()
    }
}

impl<T: 'static> Drop for RegisteredDroppedHandles<T> {
    fn drop(&mut self) {
        self.router.unregister(self.salt, &self.dropped);
    }
}

const fn generation_range_for_salt(salt: u16) -> (u32, u32) {
    if salt == 0 {
        return (1, 0xFFFF);
    }
    let prefix = (salt as u32) << 16;
    (prefix | 1, prefix | 0xFFFF)
}

const fn salt_of_generation(generation: u32) -> u16 {
    (generation >> 16) as u16
}

#[cfg(test)]
#[path = "tests/dropped_handles/mod.rs"]
mod tests;
