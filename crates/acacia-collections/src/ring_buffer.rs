use std::mem::MaybeUninit;

/// Policy applied when `push` is called on a buffer that is already at capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverflowPolicy {
    /// Reject the push; the buffer is unchanged and the value is returned to
    /// the caller in `Err`.
    Error,
    /// Drop the oldest element to make room for the new one; the displaced
    /// element is returned to the caller inside `Ok(Some(_))`.
    OverwriteOldest,
}

/// A fixed-capacity FIFO circular buffer.
///
/// Backed by a single heap allocation of `capacity` slots. Elements are pushed
/// to the back and popped from the front. When the buffer is full, the
/// configured `OverflowPolicy` determines whether further pushes are rejected
/// or overwrite the oldest element.
pub struct RingBuffer<T> {
    storage: Box<[MaybeUninit<T>]>,
    read_head: usize,
    write_head: usize,
    len: usize,
    policy: OverflowPolicy,
}

impl<T> RingBuffer<T> {
    /// Create a buffer with the given fixed capacity and overflow policy.
    ///
    /// # Panics
    ///
    /// Panics if `capacity` is zero.
    pub fn new(capacity: usize, policy: OverflowPolicy) -> Self {
        assert!(capacity > 0, "RingBuffer::new: capacity must be > 0");
        let mut storage = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            storage.push(MaybeUninit::uninit());
        }
        Self {
            storage: storage.into_boxed_slice(),
            read_head: 0,
            write_head: 0,
            len: 0,
            policy,
        }
    }

    /// Push an element to the back.
    ///
    /// Returns `Ok(None)` if the element was stored and the buffer was not at
    /// capacity. Returns `Ok(Some(old))` if the buffer was full and the
    /// configured policy is `OverwriteOldest` (`old` is the displaced front
    /// element). Returns `Err(value)` if the buffer was full and the policy is
    /// `Error` (the caller retains ownership of `value`).
    pub fn push(&mut self, value: T) -> Result<Option<T>, T> {
        let cap = self.capacity();
        if self.len < cap {
            // Safety: write_head is in 0..cap and the slot is currently
            // uninitialized because len < cap means we have not yet wrapped
            // around to overwrite this slot.
            unsafe {
                self.storage[self.write_head].as_mut_ptr().write(value);
            }
            self.write_head = (self.write_head + 1) % cap;
            self.len += 1;
            Ok(None)
        } else {
            match self.policy {
                OverflowPolicy::Error => Err(value),
                OverflowPolicy::OverwriteOldest => {
                    // Safety: len == cap so every slot is initialized; the
                    // slot at read_head holds the oldest live element.
                    let displaced = unsafe { self.storage[self.read_head].assume_init_read() };
                    self.read_head = (self.read_head + 1) % cap;
                    // Safety: we just vacated the slot at write_head by
                    // reading-out read_head; with len == cap write_head ==
                    // read_head (pre-advance), so the slot is now logically
                    // uninitialized and safe to overwrite.
                    unsafe {
                        self.storage[self.write_head].as_mut_ptr().write(value);
                    }
                    self.write_head = (self.write_head + 1) % cap;
                    Ok(Some(displaced))
                }
            }
        }
    }

    /// Pop the front (oldest) element. Returns `None` if the buffer is empty.
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        // Safety: len > 0 means the slot at read_head is initialized.
        let value = unsafe { self.storage[self.read_head].assume_init_read() };
        self.read_head = (self.read_head + 1) % self.capacity();
        self.len -= 1;
        Some(value)
    }

    /// Peek at the front (oldest) element without removing it.
    pub fn front(&self) -> Option<&T> {
        if self.len == 0 {
            return None;
        }
        // Safety: len > 0 means the slot at read_head is initialized.
        Some(unsafe { self.storage[self.read_head].assume_init_ref() })
    }

    /// Peek at the back (newest) element without removing it.
    pub fn back(&self) -> Option<&T> {
        if self.len == 0 {
            return None;
        }
        let cap = self.capacity();
        let back_idx = (self.write_head + cap - 1) % cap;
        // Safety: len > 0 means at least one element has been written; the
        // slot one before write_head holds the most recently written element.
        Some(unsafe { self.storage[back_idx].assume_init_ref() })
    }

    /// Access an element by logical index, where 0 is the front (oldest) and
    /// `len - 1` is the back (newest). Returns `None` if `index >= len`.
    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        let slot = (self.read_head + index) % self.capacity();
        // Safety: index < len so the slot at (read_head + index) % capacity
        // is initialized.
        Some(unsafe { self.storage[slot].assume_init_ref() })
    }

    /// Number of elements currently stored.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Maximum number of elements the buffer can hold.
    pub fn capacity(&self) -> usize {
        self.storage.len()
    }

    /// Returns `true` if the buffer contains no elements.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` if the buffer is at capacity.
    pub fn is_full(&self) -> bool {
        self.len == self.capacity()
    }

    /// Drop all live elements and reset the buffer to empty.
    pub fn clear(&mut self) {
        while self.pop().is_some() {}
    }

    /// Iterate over elements from front (oldest) to back (newest).
    pub fn iter(&self) -> Iter<'_, T> {
        Iter {
            buffer: self,
            index: 0,
        }
    }

    /// Drain all elements front-to-back, leaving the buffer empty.
    ///
    /// Dropping the returned iterator before exhaustion still drops every
    /// remaining element.
    pub fn drain(&mut self) -> Drain<'_, T> {
        Drain { buffer: self }
    }
}

impl<T> Drop for RingBuffer<T> {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Iterator returned by [`RingBuffer::iter`].
pub struct Iter<'a, T> {
    buffer: &'a RingBuffer<T>,
    index: usize,
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.buffer.get(self.index)?;
        self.index += 1;
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.buffer.len.saturating_sub(self.index);
        (remaining, Some(remaining))
    }
}

impl<'a, T> ExactSizeIterator for Iter<'a, T> {}

/// Iterator returned by [`RingBuffer::drain`].
pub struct Drain<'a, T> {
    buffer: &'a mut RingBuffer<T>,
}

impl<'a, T> Iterator for Drain<'a, T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        self.buffer.pop()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.buffer.len, Some(self.buffer.len))
    }
}

impl<'a, T> ExactSizeIterator for Drain<'a, T> {}

impl<'a, T> Drop for Drain<'a, T> {
    fn drop(&mut self) {
        while self.buffer.pop().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    #[should_panic(expected = "capacity must be > 0")]
    fn new_with_zero_capacity_panics() {
        let _: RingBuffer<u32> = RingBuffer::new(0, OverflowPolicy::Error);
    }

    #[test]
    fn empty_buffer_initial_state() {
        let buf: RingBuffer<u32> = RingBuffer::new(4, OverflowPolicy::Error);
        assert_eq!(buf.len(), 0);
        assert_eq!(buf.capacity(), 4);
        assert!(buf.is_empty());
        assert!(!buf.is_full());
        assert_eq!(buf.front(), None);
        assert_eq!(buf.back(), None);
        assert_eq!(buf.get(0), None);
    }

    #[test]
    fn empty_buffer_pop_returns_none() {
        let mut buf: RingBuffer<u32> = RingBuffer::new(2, OverflowPolicy::Error);
        assert_eq!(buf.pop(), None);
        assert!(buf.is_empty());
    }

    #[test]
    fn push_then_pop_preserves_value() {
        let mut buf = RingBuffer::new(4, OverflowPolicy::Error);
        assert_eq!(buf.push(10u32), Ok(None));
        assert_eq!(buf.push(20), Ok(None));
        assert_eq!(buf.push(30), Ok(None));
        assert_eq!(buf.len(), 3);
        assert_eq!(buf.front(), Some(&10));
        assert_eq!(buf.back(), Some(&30));
        assert_eq!(buf.pop(), Some(10));
        assert_eq!(buf.pop(), Some(20));
        assert_eq!(buf.pop(), Some(30));
        assert_eq!(buf.pop(), None);
    }

    #[test]
    fn push_on_full_error_policy_returns_value() {
        let mut buf = RingBuffer::new(2, OverflowPolicy::Error);
        assert_eq!(buf.push(1u32), Ok(None));
        assert_eq!(buf.push(2), Ok(None));
        assert!(buf.is_full());
        assert_eq!(buf.push(3), Err(3));
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.front(), Some(&1));
        assert_eq!(buf.back(), Some(&2));
    }

    #[test]
    fn push_on_full_overwrite_policy_returns_oldest() {
        let mut buf = RingBuffer::new(3, OverflowPolicy::OverwriteOldest);
        buf.push(1u32).unwrap();
        buf.push(2).unwrap();
        buf.push(3).unwrap();
        assert!(buf.is_full());
        assert_eq!(buf.push(4), Ok(Some(1)));
        assert_eq!(buf.push(5), Ok(Some(2)));
        assert_eq!(buf.len(), 3);
        assert_eq!(buf.front(), Some(&3));
        assert_eq!(buf.back(), Some(&5));
        let collected: Vec<u32> = buf.iter().copied().collect();
        assert_eq!(collected, vec![3, 4, 5]);
    }

    #[test]
    fn clear_empties_and_resets() {
        let mut buf = RingBuffer::new(3, OverflowPolicy::Error);
        buf.push(1u32).unwrap();
        buf.push(2).unwrap();
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.len(), 0);
        assert_eq!(buf.front(), None);
        assert_eq!(buf.back(), None);

        buf.push(7).unwrap();
        buf.push(8).unwrap();
        buf.push(9).unwrap();
        let collected: Vec<u32> = buf.iter().copied().collect();
        assert_eq!(collected, vec![7, 8, 9]);
    }

    #[test]
    fn iter_yields_front_to_back() {
        let mut buf = RingBuffer::new(4, OverflowPolicy::OverwriteOldest);
        for v in 0u32..6 {
            buf.push(v).unwrap();
        }
        let collected: Vec<u32> = buf.iter().copied().collect();
        assert_eq!(collected, vec![2, 3, 4, 5]);
        assert_eq!(buf.len(), 4);
    }

    #[test]
    fn drain_yields_front_to_back_and_empties() {
        let mut buf = RingBuffer::new(4, OverflowPolicy::Error);
        buf.push(10u32).unwrap();
        buf.push(20).unwrap();
        buf.push(30).unwrap();
        let drained: Vec<u32> = buf.drain().collect();
        assert_eq!(drained, vec![10, 20, 30]);
        assert!(buf.is_empty());
        assert_eq!(buf.pop(), None);
    }

    #[test]
    fn get_maps_through_wrap() {
        let mut buf = RingBuffer::new(4, OverflowPolicy::Error);
        for v in 0u32..4 {
            buf.push(v).unwrap();
        }
        assert_eq!(buf.pop(), Some(0));
        assert_eq!(buf.pop(), Some(1));
        buf.push(10).unwrap();
        buf.push(11).unwrap();
        assert_eq!(buf.get(0), Some(&2));
        assert_eq!(buf.get(1), Some(&3));
        assert_eq!(buf.get(2), Some(&10));
        assert_eq!(buf.get(3), Some(&11));
        assert_eq!(buf.get(4), None);
    }

    #[test]
    fn capacity_one_behaves() {
        let mut buf = RingBuffer::new(1, OverflowPolicy::OverwriteOldest);
        assert_eq!(buf.push(1u32), Ok(None));
        assert!(buf.is_full());
        assert_eq!(buf.front(), Some(&1));
        assert_eq!(buf.back(), Some(&1));
        assert_eq!(buf.push(2), Ok(Some(1)));
        assert_eq!(buf.front(), Some(&2));
        assert_eq!(buf.pop(), Some(2));
        assert!(buf.is_empty());
    }

    #[derive(Clone, Debug)]
    struct DropCounter {
        counter: Arc<AtomicUsize>,
    }

    impl DropCounter {
        fn new(counter: Arc<AtomicUsize>) -> Self {
            Self { counter }
        }
    }

    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn drop_buffer_drops_every_live_element() {
        let counter = Arc::new(AtomicUsize::new(0));
        {
            let mut buf = RingBuffer::new(8, OverflowPolicy::Error);
            for _ in 0..5 {
                buf.push(DropCounter::new(counter.clone())).unwrap();
            }
            assert_eq!(counter.load(Ordering::SeqCst), 0);
        }
        assert_eq!(counter.load(Ordering::SeqCst), 5);
    }

    #[test]
    fn clear_drops_every_live_element() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut buf = RingBuffer::new(4, OverflowPolicy::Error);
        for _ in 0..4 {
            buf.push(DropCounter::new(counter.clone())).unwrap();
        }
        buf.clear();
        assert_eq!(counter.load(Ordering::SeqCst), 4);
        assert!(buf.is_empty());
    }

    #[test]
    fn overwrite_drops_displaced_element_exactly_once() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut buf = RingBuffer::new(2, OverflowPolicy::OverwriteOldest);
        buf.push(DropCounter::new(counter.clone())).unwrap();
        buf.push(DropCounter::new(counter.clone())).unwrap();
        let displaced = buf.push(DropCounter::new(counter.clone())).unwrap();
        assert!(displaced.is_some());
        assert_eq!(counter.load(Ordering::SeqCst), 0);
        drop(displaced);
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        drop(buf);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn drain_dropped_early_still_drops_remaining() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut buf = RingBuffer::new(4, OverflowPolicy::Error);
        for _ in 0..4 {
            buf.push(DropCounter::new(counter.clone())).unwrap();
        }
        {
            let mut drain = buf.drain();
            let _first = drain.next().unwrap();
            assert_eq!(counter.load(Ordering::SeqCst), 0);
        }
        assert_eq!(counter.load(Ordering::SeqCst), 4);
        assert!(buf.is_empty());
    }

    #[test]
    fn error_policy_rejected_push_does_not_drop_value() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut buf = RingBuffer::new(1, OverflowPolicy::Error);
        buf.push(DropCounter::new(counter.clone())).unwrap();
        let rejected = buf.push(DropCounter::new(counter.clone()));
        let recovered = match rejected {
            Err(v) => v,
            Ok(_) => panic!("expected Err"),
        };
        assert_eq!(counter.load(Ordering::SeqCst), 0);
        drop(recovered);
        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[derive(Clone, Debug)]
    enum Op {
        Push(u32),
        Pop,
    }

    fn op_strategy() -> impl Strategy<Value = Op> {
        prop_oneof![any::<u32>().prop_map(Op::Push), Just(Op::Pop),]
    }

    fn run_against_model(capacity: usize, policy: OverflowPolicy, ops: &[Op]) {
        let mut buf = RingBuffer::<u32>::new(capacity, policy);
        let mut model: VecDeque<u32> = VecDeque::with_capacity(capacity);
        for op in ops {
            match op.clone() {
                Op::Push(v) => {
                    let actual = buf.push(v);
                    let expected = if model.len() < capacity {
                        model.push_back(v);
                        Ok(None)
                    } else {
                        match policy {
                            OverflowPolicy::Error => Err(v),
                            OverflowPolicy::OverwriteOldest => {
                                let old = model.pop_front();
                                model.push_back(v);
                                Ok(old)
                            }
                        }
                    };
                    assert_eq!(actual, expected, "push divergence");
                }
                Op::Pop => {
                    let actual = buf.pop();
                    let expected = model.pop_front();
                    assert_eq!(actual, expected, "pop divergence");
                }
            }
            assert_eq!(buf.len(), model.len(), "len divergence");
            assert_eq!(buf.is_empty(), model.is_empty());
            assert_eq!(buf.is_full(), model.len() == capacity);
            assert_eq!(buf.front(), model.front());
            assert_eq!(buf.back(), model.back());
            let buf_items: Vec<u32> = buf.iter().copied().collect();
            let model_items: Vec<u32> = model.iter().copied().collect();
            assert_eq!(buf_items, model_items, "iter divergence");
        }
    }

    proptest! {
        #[test]
        fn ringbuffer_matches_vecdeque_error_policy(
            capacity in 1usize..=64,
            ops in proptest::collection::vec(op_strategy(), 0..200),
        ) {
            run_against_model(capacity, OverflowPolicy::Error, &ops);
        }

        #[test]
        fn ringbuffer_matches_vecdeque_overwrite_policy(
            capacity in 1usize..=64,
            ops in proptest::collection::vec(op_strategy(), 0..200),
        ) {
            run_against_model(capacity, OverflowPolicy::OverwriteOldest, &ops);
        }
    }
}
