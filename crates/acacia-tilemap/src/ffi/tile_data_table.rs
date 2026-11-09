//! The script-owned tile data objects behind the codec exports' `u64` ids.

use std::sync::{Mutex, MutexGuard, PoisonError};

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::HandleTable;
use acacia_scripting_core::error_buffer::set_last_error;

/// Tile data handed to C# by generational id. Id `0` is the null handle; any
/// other id that is not live was disposed or never issued.
pub(crate) struct TileDataTable<T>(Mutex<HandleTable<T>>);

impl<T> TileDataTable<T> {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(HandleTable::new()))
    }

    fn lock(&self) -> MutexGuard<'_, HandleTable<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores `data` and returns its id, or `0` with the reason as the last
    /// error.
    pub(crate) fn insert(&self, data: T) -> u64 {
        self.lock().insert(data).unwrap_or_else(|| {
            set_last_error("every tile data handle is in use");
            0
        })
    }

    /// Drops the data behind `id`. An id that is not live is a no-op.
    pub(crate) fn remove(&self, id: u64) {
        let removed = self.lock().remove(id);
        drop(removed);
    }

    /// Runs `f` on the data behind `id`, or refuses an id that is not live:
    /// `InvalidArgument` for `0`, `InvalidHandle` for any other, with the
    /// reason as the last error.
    pub(crate) fn with<R>(&self, id: u64, f: impl FnOnce(&mut T) -> R) -> Result<R, StatusCode> {
        if id == 0 {
            set_last_error("null tile data handle");
            return Err(StatusCode::InvalidArgument);
        }
        match self.lock().get_mut(id) {
            Some(data) => Ok(f(data)),
            None => {
                set_last_error(&format!("tile data handle {id} is not live"));
                Err(StatusCode::InvalidHandle)
            }
        }
    }
}
