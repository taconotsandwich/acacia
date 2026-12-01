//! Thread-safe single-slot mailbox shared between worker threads and editor UI views.

use std::sync::{Mutex, PoisonError};

/// Single-slot thread-safe mailbox holding a value of type `T`.
#[derive(Debug)]
pub struct Mailbox<T>(Mutex<T>);

impl<T: Default> Default for Mailbox<T> {
    fn default() -> Self {
        Self(Mutex::new(T::default()))
    }
}

impl<T> Mailbox<T> {
    pub fn with<R>(&self, access: impl FnOnce(&mut T) -> R) -> R {
        access(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn take_default(&self) -> T
    where
        T: Default,
    {
        self.with(std::mem::take)
    }
}

impl<T> Mailbox<Option<T>> {
    pub fn put(&self, word: T) {
        self.with(|slot| *slot = Some(word));
    }

    pub fn take(&self) -> Option<T> {
        self.with(Option::take)
    }
}
