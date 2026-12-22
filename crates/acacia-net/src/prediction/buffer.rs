//! Ring buffer of input frames, ordered by sequence number.
//!
//! The buffer holds inputs the client has applied locally but the server has
//! not confirmed. On every snapshot, inputs up to the confirmed one are
//! dropped and the rest are applied again.
//!
//! The buffer is bounded. A full buffer means the server has confirmed nothing
//! for that many inputs; a push then evicts the oldest one, which the server
//! will confirm first.

use std::collections::VecDeque;

use crate::prediction::seq::InputSeq;

/// One buffered local input together with the seq it was tagged with.
#[derive(Debug, Clone)]
pub struct InputFrame<I> {
    pub seq: InputSeq,
    pub input: I,
}

/// Ring buffer of input frames waiting for server confirmation.
///
/// Generic over the input type `I`. Insertion order is `seq` order: a frame
/// that is not after the newest one is a caller bug, which debug builds
/// assert.
pub struct InputBuffer<I> {
    /// Ordered by seq, oldest first.
    frames: VecDeque<InputFrame<I>>,
    /// Capacity in frames. When full, `push` evicts the front.
    capacity: usize,
}

impl<I> InputBuffer<I> {
    /// An empty buffer that holds at most `capacity` frames.
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(capacity > 0, "InputBuffer capacity must be > 0");
        Self {
            frames: VecDeque::new(),
            capacity,
        }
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

    /// All buffered frames, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &InputFrame<I>> {
        self.frames.iter()
    }

    #[cfg(feature = "script-replication")]
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut InputFrame<I>> {
        self.frames.iter_mut()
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

    /// Newest buffered seq, if any.
    pub fn last_seq(&self) -> Option<InputSeq> {
        self.frames.back().map(|f| f.seq)
    }
}

#[cfg(test)]
#[path = "../tests/prediction/buffer/mod.rs"]
mod tests;
