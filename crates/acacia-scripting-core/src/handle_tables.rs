//! Thread-safe handle tables for objects and async operations exposed to scripts.

use alloc::format;
use alloc::string::String;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::abi::HandleTable;
use crate::error_buffer::set_last_error;
use crate::handle_ids::alloc_handle;
use crate::status::StatusCode;

/// Mutex-guarded generational `u64` handle table for synchronous objects owned
/// across FFI.
///
/// Id `0` is never allocated and any stale or unissued handle fails lookup.
pub struct SyncHandleTable<T>(Mutex<HandleTable<T>>);

impl<T> SyncHandleTable<T> {
    /// Creates an empty table usable inside a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(HandleTable::new()))
    }

    fn lock(&self) -> MutexGuard<'_, HandleTable<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores `value` and returns its generational id, or `None` when the table
    /// is full.
    pub fn insert(&self, value: T) -> Option<u64> {
        self.lock().insert(value)
    }

    /// Stores `value` and returns its generational id, or sets `exhaustion_message`
    /// as the last error and returns `0`.
    pub fn insert_or_error(&self, value: T, exhaustion_message: &str) -> u64 {
        self.insert(value).unwrap_or_else(|| {
            set_last_error(exhaustion_message);
            0
        })
    }

    /// Clones the live entry behind `id`, or returns `None` when `id` is not
    /// live.
    #[must_use]
    pub fn get_cloned(&self, id: u64) -> Option<T>
    where
        T: Clone,
    {
        self.lock().get(id).cloned()
    }

    /// Removes and drops the entry behind `id`. Non-live ids (including `0`) are
    /// no-ops.
    pub fn remove(&self, id: u64) -> Option<T> {
        self.lock().remove(id)
    }

    /// Mutates the entry behind `id`, returning `None` if `id` is not live.
    pub fn with_mut<R>(&self, id: u64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.lock().get_mut(id).map(f)
    }

    /// Mutates the entry behind `id`, reporting `InvalidArgument` on `0` and
    /// `InvalidHandle` on any other non-live handle with `kind` in the error
    /// message.
    pub fn with_status<R>(&self, id: u64, kind: &str, f: impl FnOnce(&mut T) -> R) -> Result<R, StatusCode> {
        if id == 0 {
            set_last_error(&format!("null {kind} handle"));
            return Err(StatusCode::InvalidArgument);
        }
        match self.lock().get_mut(id) {
            Some(entry) => Ok(f(entry)),
            None => {
                set_last_error(&format!("{kind} handle {id} is not live"));
                Err(StatusCode::InvalidHandle)
            }
        }
    }
}

impl<T> Default for SyncHandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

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

#[cfg(test)]
#[path = "tests/handle_tables/mod.rs"]
mod tests;
