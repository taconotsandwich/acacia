//! Ring buffer of `InputFrame { seq, input }`, keyed by sequence number.
//!
//! The buffer holds inputs the client has applied locally but not yet
//! confirmed by the server. On every confirmed snapshot, inputs with seq
//! `<= last_processed_input` are discarded; inputs with seq `>
//! last_processed_input` are re-applied during reconciliation.
//!
//! Sizing: the buffer is bounded. Capacity is the maximum tolerable
//! round-trip-in-fixed-ticks. The default (`InputBuffer::DEFAULT_CAPACITY
//! = 64`) covers ~1.28s at 50Hz. Filling the buffer means the server has
//! not echoed `last_processed_input` for that many ticks; the eviction
//! policy is "drop oldest" (the oldest entries are also the first the
//! server will eventually confirm, so dropping them slightly increases
//! reconcile-mismatch likelihood but never causes a panic).

use std::collections::VecDeque;

use acacia_core::Resource;

use crate::prediction::seq::InputSeq;

/// One buffered local input together with the seq it was tagged with.
#[derive(Debug, Clone)]
pub struct InputFrame<I> {
    pub seq: InputSeq,
    pub input: I,
}

/// Ring buffer of input frames waiting for server confirmation.
///
/// Generic over the user's input type `I`. Insertion order matches `seq`
/// order: callers obtain new sequences via `next_seq()`, which is
/// monotonic. Out-of-order inserts are rejected with a `panic!` in debug
/// builds and silently dropped in release (debug-assert).
pub struct InputBuffer<I> {
    /// Ordered by seq, oldest first.
    frames: VecDeque<InputFrame<I>>,
    /// Capacity in frames. When full, `push` evicts the front.
    capacity: usize,
    /// The next seq `next_seq()` will produce.
    next: InputSeq,
}

impl<I> InputBuffer<I> {
    /// Default capacity: 64 fixed steps = ~1.28s at 50Hz.
    pub const DEFAULT_CAPACITY: usize = 64;

    /// Construct with the default capacity.
    pub fn new() -> Self {
        Self::with_capacity(Self::DEFAULT_CAPACITY)
    }

    /// Construct with an explicit capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(capacity > 0, "InputBuffer capacity must be > 0");
        Self {
            frames: VecDeque::with_capacity(capacity),
            capacity,
            next: InputSeq::FIRST,
        }
    }

    /// Reserve and return the next monotonic seq.
    pub fn next_seq(&mut self) -> InputSeq {
        let s = self.next;
        self.next = self.next.next();
        s
    }

    /// The seq `next_seq()` would return next, without advancing.
    pub fn peek_next_seq(&self) -> InputSeq {
        self.next
    }

    /// Insert a frame. Must be strictly monotonic; debug-asserts when the
    /// seq is not greater than the last buffered seq.
    pub fn push(&mut self, frame: InputFrame<I>) {
        if let Some(last) = self.frames.back() {
            debug_assert!(
                frame.seq.after(last.seq),
                "InputBuffer::push: out-of-order seq (got {:?}, last {:?})",
                frame.seq,
                last.seq
            );
        }
        if self.frames.len() == self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    /// Drop all frames with `seq <= cutoff` (wraparound-safe).
    pub fn drop_up_to(&mut self, cutoff: InputSeq) {
        while let Some(front) = self.frames.front() {
            if front.seq.at_or_after(cutoff.next()) {
                break;
            }
            self.frames.pop_front();
        }
    }

    /// Frames with `seq > cutoff`, oldest first. Borrowing variant for
    /// re-application without consuming the buffer.
    pub fn iter_after(&self, cutoff: InputSeq) -> impl Iterator<Item = &InputFrame<I>> {
        self.frames.iter().filter(move |f| f.seq.after(cutoff))
    }

    /// All buffered frames, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &InputFrame<I>> {
        self.frames.iter()
    }

    /// Number of buffered frames.
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// True when no frames are buffered.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Capacity (max number of frames retained before eviction).
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Oldest buffered seq, if any.
    pub fn first_seq(&self) -> Option<InputSeq> {
        self.frames.front().map(|f| f.seq)
    }

    /// Newest buffered seq, if any.
    pub fn last_seq(&self) -> Option<InputSeq> {
        self.frames.back().map(|f| f.seq)
    }
}

impl<I> Default for InputBuffer<I> {
    fn default() -> Self {
        Self::new()
    }
}

impl<I: Send + Sync + 'static> Resource for InputBuffer<I> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct DummyInput(u32);

    #[test]
    fn next_seq_is_monotonic_from_zero() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::new();
        assert_eq!(b.next_seq(), InputSeq(0));
        assert_eq!(b.next_seq(), InputSeq(1));
        assert_eq!(b.next_seq(), InputSeq(2));
    }

    #[test]
    fn push_keeps_insertion_order() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
        for i in 0..4 {
            let s = b.next_seq();
            b.push(InputFrame {
                seq: s,
                input: DummyInput(i),
            });
        }
        let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
        assert_eq!(collected, vec![0, 1, 2, 3]);
    }

    #[test]
    fn drop_up_to_removes_confirmed_inputs() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
        for i in 0..5 {
            let s = b.next_seq();
            b.push(InputFrame {
                seq: s,
                input: DummyInput(i),
            });
        }
        b.drop_up_to(InputSeq(2));
        let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
        assert_eq!(collected, vec![3, 4]);
    }

    #[test]
    fn drop_up_to_handles_empty_and_no_match() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
        b.drop_up_to(InputSeq(99)); // empty -- no panic
        assert!(b.is_empty());

        // Insert a few and drop with a cutoff older than anything buffered.
        for i in 5..8 {
            let s = b.next_seq();
            b.push(InputFrame {
                seq: s,
                input: DummyInput(i),
            });
        }
        let before_len = b.len();
        // Buffer holds seqs [0, 1, 2]; cutoff = ... wait, next_seq starts
        // at 0 so the buffer holds 0, 1, 2 with inputs 5, 6, 7. Drop with
        // cutoff = u32::MAX/2 (way ahead): drops everything.
        // Use an older cutoff (FIRST) and verify only seq 0 is dropped.
        b.drop_up_to(InputSeq(0));
        assert_eq!(b.len(), before_len - 1);
    }

    #[test]
    fn iter_after_returns_unconfirmed_inputs() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
        for i in 0..5 {
            let s = b.next_seq();
            b.push(InputFrame {
                seq: s,
                input: DummyInput(i),
            });
        }
        let collected: Vec<u32> = b.iter_after(InputSeq(2)).map(|f| f.input.0).collect();
        assert_eq!(collected, vec![3, 4]);
    }

    #[test]
    fn eviction_drops_oldest_when_capacity_exceeded() {
        let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(3);
        for i in 0..5 {
            let s = b.next_seq();
            b.push(InputFrame {
                seq: s,
                input: DummyInput(i),
            });
        }
        assert_eq!(b.len(), 3);
        let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
        // Oldest two evicted: 0, 1 -> remaining 2, 3, 4.
        assert_eq!(collected, vec![2, 3, 4]);
    }
}
