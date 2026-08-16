use std::cell::UnsafeCell;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const EXCLUSIVE_BORROW: usize = usize::MAX;

struct BorrowState(AtomicUsize);

impl BorrowState {
    const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    fn acquire_shared(&self, name: &'static str) -> Arc<BorrowToken<'_>> {
        let mut state = self.0.load(Ordering::Relaxed);
        loop {
            assert_ne!(
                state, EXCLUSIVE_BORROW,
                "{name} is already exclusively borrowed"
            );
            let next = state
                .checked_add(1)
                .filter(|next| *next != EXCLUSIVE_BORROW)
                .unwrap_or_else(|| panic!("{name} shared borrow count overflowed"));
            match self
                .0
                .compare_exchange_weak(state, next, Ordering::Acquire, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(actual) => state = actual,
            }
        }

        Arc::new(BorrowToken {
            state: &self.0,
            exclusive: false,
        })
    }

    fn acquire_exclusive(&self, name: &'static str) -> Arc<BorrowToken<'_>> {
        self.0
            .compare_exchange(0, EXCLUSIVE_BORROW, Ordering::Acquire, Ordering::Relaxed)
            .unwrap_or_else(|_| panic!("{name} is already borrowed"));
        Arc::new(BorrowToken {
            state: &self.0,
            exclusive: true,
        })
    }

    fn assert_not_exclusive(&self, name: &'static str) {
        assert_ne!(
            self.0.load(Ordering::Relaxed),
            EXCLUSIVE_BORROW,
            "{name} is already exclusively borrowed"
        );
    }
}

struct BorrowToken<'a> {
    state: &'a AtomicUsize,
    exclusive: bool,
}

impl Drop for BorrowToken<'_> {
    fn drop(&mut self) {
        if self.exclusive {
            let previous = self.state.swap(0, Ordering::Release);
            debug_assert_eq!(previous, EXCLUSIVE_BORROW);
        } else {
            let previous = self.state.fetch_sub(1, Ordering::Release);
            debug_assert!(previous > 0 && previous != EXCLUSIVE_BORROW);
        }
    }
}

pub(crate) struct BorrowCell<T> {
    value: UnsafeCell<T>,
    state: BorrowState,
    name: &'static str,
}

impl<T> BorrowCell<T> {
    pub(crate) fn new(value: T) -> Self {
        Self::new_named(value, std::any::type_name::<T>())
    }

    pub(crate) fn new_named(value: T, name: &'static str) -> Self {
        Self {
            value: UnsafeCell::new(value),
            state: BorrowState::new(),
            name,
        }
    }

    pub(crate) fn borrow(&self) -> Borrow<'_, T> {
        let token = self.state.acquire_shared(self.name);
        Borrow::new(
            // SAFETY: the shared borrow state excludes an exclusive projection.
            unsafe { &*self.value.get() },
            token,
        )
    }

    pub(crate) fn borrow_mut(&self) -> BorrowMut<'_, T> {
        let token = self.state.acquire_exclusive(self.name);
        BorrowMut::new(
            // SAFETY: the exclusive borrow state excludes every other projection.
            unsafe { &mut *self.value.get() },
            token,
        )
    }

    /// Shared projection without a token: refuses a live exclusive projection
    /// and nothing else. A `borrow_mut` taken after this returns is not seen,
    /// so it serves the plain `&Resources` / `&Events` reads; scheduled access
    /// goes through [`borrow`](Self::borrow).
    pub(crate) fn get(&self) -> &T {
        self.state.assert_not_exclusive(self.name);
        // SAFETY: no exclusive projection is live at this point; shared
        // projections may coexist with the returned reference.
        unsafe { &*self.value.get() }
    }

    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }

    pub(crate) fn into_inner(self) -> T {
        self.value.into_inner()
    }

    pub(crate) fn as_ptr(&self) -> *mut T {
        self.value.get()
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }
}

// SAFETY: `T: Sync` permits concurrent shared projections, and `T: Send`
// permits an exclusive projection on another thread. The atomic borrow state
// allows multiple shared projections or one exclusive projection, keeping the
// two access paths apart.
unsafe impl<T: Send + Sync> Sync for BorrowCell<T> {}

pub struct Borrow<'a, T: ?Sized> {
    value: &'a T,
    token: Arc<BorrowToken<'a>>,
}

impl<'a, T: ?Sized> Borrow<'a, T> {
    fn new(value: &'a T, token: Arc<BorrowToken<'a>>) -> Self {
        Self { value, token }
    }

    pub(crate) fn map<U: ?Sized>(self, project: impl FnOnce(&'a T) -> &'a U) -> Borrow<'a, U> {
        let Self { value, token } = self;
        Borrow {
            value: project(value),
            token,
        }
    }
}

impl<'a, T> Borrow<'a, [T]> {
    pub(crate) fn as_slice(&self) -> &'a [T] {
        self.value
    }

    pub(crate) fn split_at(self, mid: usize) -> (Self, Self) {
        let Self { value, token } = self;
        let (left, right) = value.split_at(mid);
        let right_token = Arc::clone(&token);
        (
            Self { value: left, token },
            Self {
                value: right,
                token: right_token,
            },
        )
    }
}

impl<T: ?Sized> Deref for Borrow<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
    }
}

pub struct BorrowMut<'a, T: ?Sized> {
    value: &'a mut T,
    token: Arc<BorrowToken<'a>>,
}

impl<'a, T: ?Sized> BorrowMut<'a, T> {
    fn new(value: &'a mut T, token: Arc<BorrowToken<'a>>) -> Self {
        Self { value, token }
    }

    pub(crate) fn filter_map<U: ?Sized>(
        self,
        project: impl FnOnce(&'a mut T) -> Option<&'a mut U>,
    ) -> Option<BorrowMut<'a, U>> {
        let Self { value, token } = self;
        Some(BorrowMut {
            value: project(value)?,
            token,
        })
    }
}

impl<'a, T> BorrowMut<'a, [T]> {
    pub(crate) fn split_at_mut(self, mid: usize) -> (Self, Self) {
        let Self { value, token } = self;
        let (left, right) = value.split_at_mut(mid);
        let right_token = Arc::clone(&token);
        (
            Self { value: left, token },
            Self {
                value: right,
                token: right_token,
            },
        )
    }

    pub(crate) fn take(&mut self, index: usize) -> Option<&'a mut T> {
        if index >= self.value.len() {
            return None;
        }
        let values = mem::take(&mut self.value);
        let (_, remaining) = values.split_at_mut(index);
        let (value, tail) = remaining
            .split_first_mut()
            .expect("index was checked above");
        self.value = tail;
        Some(value)
    }
}

impl<T: ?Sized> Deref for BorrowMut<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
    }
}

impl<T: ?Sized> DerefMut for BorrowMut<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value
    }
}
