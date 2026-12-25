//! Pollable handles to the engine's asynchronous operations.

use alloc::boxed::Box;

use crate::__private::sync::Mutex;

/// Backend driver behind a pollable [`Task`].
pub trait TaskHandle<T, E>: Send {
    /// Whether the background operation has finished.
    fn is_done(&self) -> bool;
    /// Take the finished result without blocking, or `None` while pending.
    fn try_take(&mut self) -> Option<Result<T, E>>;
}

struct ReadyTaskHandle<T, E>(Option<Result<T, E>>);

impl<T: Send, E: Send> TaskHandle<T, E> for ReadyTaskHandle<T, E> {
    fn is_done(&self) -> bool {
        true
    }

    fn try_take(&mut self) -> Option<Result<T, E>> {
        self.0.take()
    }
}

struct MappedTaskHandle<T, U, E, F> {
    inner: Box<dyn TaskHandle<T, E>>,
    map: Option<F>,
    _marker: core::marker::PhantomData<fn() -> U>,
}

impl<T, U, E, F> TaskHandle<U, E> for MappedTaskHandle<T, U, E, F>
where
    T: Send + 'static,
    U: Send + 'static,
    E: Send + 'static,
    F: FnOnce(T) -> Result<U, E> + Send + 'static,
{
    fn is_done(&self) -> bool {
        self.inner.is_done()
    }

    fn try_take(&mut self) -> Option<Result<U, E>> {
        let result = self.inner.try_take()?;
        let map = self.map.take()?;
        Some(result.and_then(map))
    }
}

/// Pollable handle to an asynchronous engine operation that ends in a `T` or
/// fails with an `E`, the Rust twin of a C# `*Async` member's awaitable.
///
/// Polling never blocks and needs no script context. Dropping the task
/// detaches it: the operation still runs. The task is `Sync` for any `Send`
/// output, so a script, which must be `Sync`, can hold one.
pub struct Task<T, E> {
    handle: Mutex<Box<dyn TaskHandle<T, E>>>,
}

impl<T: Send + 'static, E: Send + 'static> Task<T, E> {
    /// Create a task that is already complete with `result`.
    pub fn ready(result: Result<T, E>) -> Self {
        Self::from_handle(ReadyTaskHandle(Some(result)))
    }

    /// Wrap a backend driver in a [`Task`].
    pub(crate) fn from_handle(handle: impl TaskHandle<T, E> + 'static) -> Self {
        Self {
            handle: Mutex::new(Box::new(handle)),
        }
    }

    /// Return `true` once the operation has finished.
    pub fn is_done(&self) -> bool {
        self.handle.lock().is_done()
    }

    /// Take the finished result without blocking, returning `Err(self)` if
    /// the operation is still running.
    pub fn try_take(mut self) -> Result<Result<T, E>, Self> {
        match self.handle.get_mut().try_take() {
            Some(result) => Ok(result),
            None => Err(self),
        }
    }

    /// Transform the task's output once it completes.
    pub fn map<U: Send + 'static>(self, f: impl FnOnce(T) -> Result<U, E> + Send + 'static) -> Task<U, E> {
        Task::from_handle(MappedTaskHandle {
            inner: self.handle.into_inner(),
            map: Some(f),
            _marker: core::marker::PhantomData,
        })
    }
}

#[cfg(test)]
#[path = "tests/task.rs"]
mod tests;
