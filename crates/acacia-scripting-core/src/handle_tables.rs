//! Thread-safe handle tables for async operations exposed to scripts.

use alloc::format;
use alloc::string::String;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::handle_ids::alloc_handle;

/// Thread-safe handle registry for in-flight asynchronous operations keyed by
/// process-unique `alloc_handle()` `u64` ids.
pub struct AsyncOpTable<T>(Mutex<Option<HashMap<u64, T>>>);

impl<T> AsyncOpTable<T> {
    /// Creates an empty registry usable inside a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn lock(&self) -> MutexGuard<'_, Option<HashMap<u64, T>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Inserts `value` under a freshly allocated non-zero handle and returns it.
    pub fn insert(&self, value: T) -> u64 {
        let handle = alloc_handle();
        let mut guard = self.lock();
        guard.get_or_insert_with(HashMap::new).insert(handle, value);
        handle
    }

    /// Runs `f` on the entry at `handle`, or returns `None` when not present.
    pub fn with_mut<R>(&self, handle: u64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut guard = self.lock();
        let map = guard.as_mut()?;
        map.get_mut(&handle).map(f)
    }

    /// Removes and returns the entry at `handle`.
    pub fn remove(&self, handle: u64) -> Option<T> {
        let mut guard = self.lock();
        guard.as_mut()?.remove(&handle)
    }

    /// Discards all pending and completed operations.
    pub fn clear(&self) {
        let mut guard = self.lock();
        if let Some(map) = guard.as_mut() {
            map.clear();
        }
    }

    /// Discards all operations, surfacing lock poison as `Err` with `label`.
    pub fn try_clear(&self, label: &str) -> Result<(), String> {
        let mut guard = self.0.lock().map_err(|_| format!("{label} poisoned"))?;
        if let Some(map) = guard.as_mut() {
            map.clear();
        }
        Ok(())
    }
}

impl<T> Default for AsyncOpTable<T> {
    fn default() -> Self {
        Self::new()
    }
}
