//! `ObjectPool<T>`: values made once and handed out again, so a game reuses
//! its bullets or effects instead of making and dropping one each time.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::num::NonZeroUsize;

type Create<T> = Box<dyn FnMut() -> T + Send + Sync>;
type Hook<T> = Box<dyn FnMut(&mut T) + Send + Sync>;
type Destroy<T> = Box<dyn FnMut(T) + Send + Sync>;

/// A pool of reusable values. [`ObjectPool::get`] hands out a released value
/// when the pool holds one and makes a new one otherwise;
/// [`ObjectPool::release`] takes a value back and keeps it for the next `get`,
/// or destroys it when the pool already holds [`ObjectPool::max_size`]
/// released values.
///
/// Hooks run on every value the pool hands out, takes back and destroys.
/// Dropping the pool destroys the released values it holds.
pub struct ObjectPool<T> {
    inactive: Vec<T>,
    active: usize,
    max_size: NonZeroUsize,
    create: Create<T>,
    on_get: Option<Hook<T>>,
    on_release: Option<Hook<T>>,
    on_destroy: Option<Destroy<T>>,
}

impl<T> ObjectPool<T> {
    /// An empty pool that makes values with `create` and keeps at most
    /// `max_size` released values.
    pub fn new(create: impl FnMut() -> T + Send + Sync + 'static, max_size: NonZeroUsize) -> Self {
        Self {
            inactive: Vec::new(),
            active: 0,
            max_size,
            create: Box::new(create),
            on_get: None,
            on_release: None,
            on_destroy: None,
        }
    }

    /// Run `on_get` on every value [`ObjectPool::get`] hands out, new or
    /// reused.
    pub fn with_on_get(mut self, on_get: impl FnMut(&mut T) + Send + Sync + 'static) -> Self {
        self.on_get = Some(Box::new(on_get));
        self
    }

    /// Run `on_release` on every value [`ObjectPool::release`] takes back,
    /// before the pool keeps or destroys it.
    pub fn with_on_release(mut self, on_release: impl FnMut(&mut T) + Send + Sync + 'static) -> Self {
        self.on_release = Some(Box::new(on_release));
        self
    }

    /// Hand every value the pool lets go to `on_destroy`: a release past
    /// [`ObjectPool::max_size`], [`ObjectPool::clear`] and dropping the pool.
    pub fn with_on_destroy(mut self, on_destroy: impl FnMut(T) + Send + Sync + 'static) -> Self {
        self.on_destroy = Some(Box::new(on_destroy));
        self
    }

    /// The most released values the pool keeps.
    pub fn max_size(&self) -> usize {
        self.max_size.get()
    }

    /// The values handed out and not yet back, plus the released values the
    /// pool holds.
    pub fn count_all(&self) -> usize {
        self.active + self.inactive.len()
    }

    /// The values handed out and not yet back.
    pub fn count_active(&self) -> usize {
        self.active
    }

    /// The released values the pool holds for the next [`ObjectPool::get`].
    pub fn count_inactive(&self) -> usize {
        self.inactive.len()
    }

    /// The most recently released value, or a new one when the pool holds
    /// none, after the `on_get` hook has run on it.
    pub fn get(&mut self) -> T {
        let mut value = match self.inactive.pop() {
            Some(value) => value,
            None => (self.create)(),
        };
        if let Some(on_get) = self.on_get.as_mut() {
            on_get(&mut value);
        }
        self.active += 1;
        value
    }

    /// Take `value` back: run the `on_release` hook on it, then keep it for a
    /// later [`ObjectPool::get`], or destroy it when the pool already holds
    /// [`ObjectPool::max_size`] released values. Hands `value` back untouched
    /// when every value the pool handed out is back already.
    pub fn release(&mut self, mut value: T) -> Result<(), T> {
        let Some(active) = self.active.checked_sub(1) else {
            return Err(value);
        };
        self.active = active;
        if let Some(on_release) = self.on_release.as_mut() {
            on_release(&mut value);
        }
        if self.inactive.len() < self.max_size.get() {
            self.inactive.push(value);
        } else if let Some(on_destroy) = self.on_destroy.as_mut() {
            on_destroy(value);
        }
        Ok(())
    }

    /// Destroy every released value the pool holds. The values handed out
    /// stay counted and can still be released.
    pub fn clear(&mut self) {
        let on_destroy = &mut self.on_destroy;
        for value in self.inactive.drain(..) {
            if let Some(on_destroy) = on_destroy.as_mut() {
                on_destroy(value);
            }
        }
    }
}

impl<T> Drop for ObjectPool<T> {
    fn drop(&mut self) {
        self.clear();
    }
}

impl<T> fmt::Debug for ObjectPool<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectPool")
            .field("count_active", &self.active)
            .field("count_inactive", &self.inactive.len())
            .field("max_size", &self.max_size)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "tests/object_pool.rs"]
mod tests;
