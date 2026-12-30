use std::sync::{Arc, Mutex, PoisonError};

use acacia_rhi::Handle;

/// Handles of registry entries whose owner was dropped where it could not
/// reach the registry, such as a Rust script's compute shader going out of
/// scope. The owner pushes its handle as it drops, and a system in the host
/// destroys the entries.
///
/// Clones share one list, so a registry hands a clone to each owner it lends
/// an entry to.
pub struct DroppedHandles<T> {
    handles: Arc<Mutex<Vec<Handle<T>>>>,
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

#[cfg(test)]
#[path = "tests/dropped_handles/mod.rs"]
mod tests;
