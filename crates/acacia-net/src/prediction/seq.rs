//! Input sequence numbers and wraparound-safe comparison.
//!
//! Each input frame is tagged with a monotonic `u32` sequence number. The
//! client sends inputs with strictly increasing sequence numbers; the
//! server echoes the last processed sequence number with every snapshot.
//!
//! **Wraparound behaviour.** `u32` is large enough that at 60Hz a tick
//! every frame wraps every ~2.27 years of uninterrupted gameplay. We
//! still implement wraparound-safe comparison because session lengths
//! exceeding ~828 days are not strictly impossible (long-running
//! dedicated servers, soak tests, fuzzers), and a panic on wrap would
//! be a worse failure mode than continuing.
//!
//! The comparison treats the difference as a *signed* `i32`: if
//! `(a - b)` wrapped to a positive `i32`, `a` is "after" `b`; if it
//! wrapped to a negative `i32`, `a` is "before" `b`. This is the
//! standard TCP sequence-number-comparison trick (RFC 1323) and is
//! correct as long as no two compared sequence numbers are more than
//! `i32::MAX` apart in the underlying monotonic ordering.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

/// Monotonic sequence number for an input frame.
///
/// New values are produced by `InputSeq::next()`. Compare with
/// `cmp_wrapping` for wraparound-safe ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct InputSeq(pub u32);

crate::core::wire::postcard_values!(InputSeq);

impl InputSeq {
    /// The first sequence number a client produces.
    pub const FIRST: InputSeq = InputSeq(0);

    /// Returns the next sequence number after `self`. Wraps from `u32::MAX`
    /// to `0`.
    pub fn next(self) -> InputSeq {
        InputSeq(self.0.wrapping_add(1))
    }

    /// Returns the previous sequence number. Wraps from `0` to `u32::MAX`.
    pub fn prev(self) -> InputSeq {
        InputSeq(self.0.wrapping_sub(1))
    }

    /// Raw `u32` value.
    pub fn value(self) -> u32 {
        self.0
    }

    /// Wraparound-safe ordering. See module docs.
    ///
    /// Returns:
    /// - `Ordering::Less` if `self` is "before" `other`,
    /// - `Ordering::Greater` if `self` is "after" `other`,
    /// - `Ordering::Equal` if equal.
    ///
    /// Correct as long as `self` and `other` are within `i32::MAX` of each
    /// other in the monotonic order; outside that window the ordering is
    /// undefined (wraparound ambiguity).
    pub fn cmp_wrapping(self, other: InputSeq) -> Ordering {
        let delta = self.0.wrapping_sub(other.0) as i32;
        match delta {
            0 => Ordering::Equal,
            d if d > 0 => Ordering::Greater,
            _ => Ordering::Less,
        }
    }

    /// True iff `self` is strictly after `other` (wraparound-safe).
    pub fn after(self, other: InputSeq) -> bool {
        matches!(self.cmp_wrapping(other), Ordering::Greater)
    }

    /// True iff `self` is strictly before `other` (wraparound-safe).
    pub fn before(self, other: InputSeq) -> bool {
        matches!(self.cmp_wrapping(other), Ordering::Less)
    }

    /// True iff `self` is at-or-after `other` (wraparound-safe).
    pub fn at_or_after(self, other: InputSeq) -> bool {
        !self.before(other)
    }
}

impl From<u32> for InputSeq {
    fn from(v: u32) -> Self {
        InputSeq(v)
    }
}

impl From<InputSeq> for u32 {
    fn from(s: InputSeq) -> Self {
        s.0
    }
}

#[cfg(test)]
#[path = "../tests/prediction/seq/mod.rs"]
mod tests;
