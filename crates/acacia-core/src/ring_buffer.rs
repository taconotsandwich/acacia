//! `RingBuffer<T>`: a first-in, first-out buffer of at most a fixed number
//! of values, and the `OverflowPolicy` a push to a full one follows.

use alloc::collections::VecDeque;
use core::num::NonZeroUsize;
use core::ops::{Index, IndexMut};

/// What [`RingBuffer::push`] does when the buffer is full.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OverflowPolicy {
    /// Refuse the value: `push` hands it back and the buffer keeps what it
    /// holds.
    #[default]
    Error,
    /// Drop the oldest value to make room for the new one.
    OverwriteOldest,
}

/// A first-in, first-out buffer that holds at most [`RingBuffer::capacity`]
/// values. Index 0 is the oldest value and `len() - 1` the newest; an index
/// at or past `len()` panics.
#[derive(Clone, Debug)]
pub struct RingBuffer<T> {
    values: VecDeque<T>,
    capacity: NonZeroUsize,
    policy: OverflowPolicy,
}

impl<T> RingBuffer<T> {
    /// An empty buffer of at most `capacity` values, which follows `policy`
    /// when a push finds it full.
    pub fn new(capacity: NonZeroUsize, policy: OverflowPolicy) -> Self {
        Self {
            values: VecDeque::new(),
            capacity,
            policy,
        }
    }

    /// The most values the buffer holds.
    pub fn capacity(&self) -> usize {
        self.capacity.get()
    }

    /// The number of values the buffer holds.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the buffer holds no value.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Whether the buffer holds [`RingBuffer::capacity`] values.
    pub fn is_full(&self) -> bool {
        self.values.len() == self.capacity.get()
    }

    /// The oldest value, or `None` when the buffer is empty.
    pub fn front(&self) -> Option<&T> {
        self.values.front()
    }

    /// The newest value, or `None` when the buffer is empty.
    pub fn back(&self) -> Option<&T> {
        self.values.back()
    }

    /// Push `value` as the newest. A full buffer drops its oldest value first
    /// under [`OverflowPolicy::OverwriteOldest`], and under
    /// [`OverflowPolicy::Error`] keeps what it holds and hands `value` back.
    pub fn push(&mut self, value: T) -> Result<(), T> {
        if self.is_full() {
            match self.policy {
                OverflowPolicy::Error => return Err(value),
                OverflowPolicy::OverwriteOldest => {
                    self.values.pop_front();
                }
            }
        }
        self.values.push_back(value);
        Ok(())
    }

    /// Take the oldest value, or `None` when the buffer is empty.
    pub fn pop(&mut self) -> Option<T> {
        self.values.pop_front()
    }

    /// Drop every value. The capacity stays.
    pub fn clear(&mut self) {
        self.values.clear();
    }
}

impl<T> Index<usize> for RingBuffer<T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        &self.values[index]
    }
}

impl<T> IndexMut<usize> for RingBuffer<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        &mut self.values[index]
    }
}

#[cfg(test)]
#[path = "tests/ring_buffer.rs"]
mod tests;
