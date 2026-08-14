use std::mem;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const EXCLUSIVE_BORROW: usize = usize::MAX;

pub(super) struct ColumnBorrowState(AtomicUsize);

impl ColumnBorrowState {
    pub(super) const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    pub(super) fn acquire_shared(&self) -> Arc<ColumnBorrowToken<'_>> {
        let mut state = self.0.load(Ordering::Relaxed);
        loop {
            assert_ne!(
                state, EXCLUSIVE_BORROW,
                "component column is already exclusively borrowed"
            );
            let next = state
                .checked_add(1)
                .filter(|next| *next != EXCLUSIVE_BORROW)
                .expect("component column shared borrow count overflowed");
            match self
                .0
                .compare_exchange_weak(state, next, Ordering::Acquire, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(actual) => state = actual,
            }
        }

        Arc::new(ColumnBorrowToken {
            state: &self.0,
            exclusive: false,
        })
    }

    pub(super) fn acquire_exclusive(&self) -> Arc<ColumnBorrowToken<'_>> {
        self.0
            .compare_exchange(0, EXCLUSIVE_BORROW, Ordering::Acquire, Ordering::Relaxed)
            .unwrap_or_else(|_| panic!("component column is already borrowed"));
        Arc::new(ColumnBorrowToken {
            state: &self.0,
            exclusive: true,
        })
    }
}

pub(super) struct ColumnBorrowToken<'a> {
    state: &'a AtomicUsize,
    exclusive: bool,
}

impl Drop for ColumnBorrowToken<'_> {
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

pub(crate) struct ColumnBorrow<'a, T: ?Sized> {
    value: &'a T,
    token: Arc<ColumnBorrowToken<'a>>,
}

impl<'a, T: ?Sized> ColumnBorrow<'a, T> {
    pub(super) fn new(value: &'a T, token: Arc<ColumnBorrowToken<'a>>) -> Self {
        Self { value, token }
    }

    pub(crate) fn map<U: ?Sized>(
        self,
        project: impl FnOnce(&'a T) -> &'a U,
    ) -> ColumnBorrow<'a, U> {
        let Self { value, token } = self;
        ColumnBorrow {
            value: project(value),
            token,
        }
    }
}

impl<'a, T> ColumnBorrow<'a, [T]> {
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

impl<T: ?Sized> Deref for ColumnBorrow<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
    }
}

pub(crate) struct ColumnBorrowMut<'a, T: ?Sized> {
    value: &'a mut T,
    token: Arc<ColumnBorrowToken<'a>>,
}

impl<'a, T: ?Sized> ColumnBorrowMut<'a, T> {
    pub(super) fn new(value: &'a mut T, token: Arc<ColumnBorrowToken<'a>>) -> Self {
        Self { value, token }
    }

    pub(crate) fn filter_map<U: ?Sized>(
        self,
        project: impl FnOnce(&'a mut T) -> Option<&'a mut U>,
    ) -> Option<ColumnBorrowMut<'a, U>> {
        let Self { value, token } = self;
        Some(ColumnBorrowMut {
            value: project(value)?,
            token,
        })
    }
}

impl<'a, T> ColumnBorrowMut<'a, [T]> {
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

impl<T: ?Sized> Deref for ColumnBorrowMut<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value
    }
}

impl<T: ?Sized> DerefMut for ColumnBorrowMut<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.value
    }
}
