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
    pub fn raw(self) -> u32 {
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
mod tests {
    use super::*;

    #[test]
    fn next_increments() {
        assert_eq!(InputSeq(0).next(), InputSeq(1));
        assert_eq!(InputSeq(5).next(), InputSeq(6));
    }

    #[test]
    fn next_wraps_around_u32_max() {
        assert_eq!(InputSeq(u32::MAX).next(), InputSeq(0));
    }

    #[test]
    fn cmp_wrapping_no_wrap() {
        assert_eq!(InputSeq(5).cmp_wrapping(InputSeq(3)), Ordering::Greater);
        assert_eq!(InputSeq(3).cmp_wrapping(InputSeq(5)), Ordering::Less);
        assert_eq!(InputSeq(7).cmp_wrapping(InputSeq(7)), Ordering::Equal);
    }

    #[test]
    fn cmp_wrapping_across_wraparound() {
        // 0 is "after" u32::MAX (we just wrapped); 1 is "after" 0.
        assert_eq!(
            InputSeq(0).cmp_wrapping(InputSeq(u32::MAX)),
            Ordering::Greater
        );
        assert_eq!(InputSeq(u32::MAX).cmp_wrapping(InputSeq(0)), Ordering::Less);
        assert_eq!(
            InputSeq(1).cmp_wrapping(InputSeq(u32::MAX - 1)),
            Ordering::Greater
        );
    }

    #[test]
    fn after_before_helpers() {
        assert!(InputSeq(10).after(InputSeq(5)));
        assert!(!InputSeq(5).after(InputSeq(10)));
        assert!(InputSeq(5).before(InputSeq(10)));
        assert!(!InputSeq(10).before(InputSeq(5)));
        assert!(InputSeq(10).at_or_after(InputSeq(10)));
        assert!(InputSeq(11).at_or_after(InputSeq(10)));
        assert!(!InputSeq(9).at_or_after(InputSeq(10)));
    }

    #[test]
    fn at_or_after_across_wraparound() {
        // 65535 -> 65536 -> ... -> u32::MAX -> 0 -> 1
        // If "current" = 1 (after wrap) and "last_seen" = u32::MAX, current
        // is at-or-after.
        assert!(InputSeq(1).at_or_after(InputSeq(u32::MAX)));
        assert!(!InputSeq(u32::MAX).at_or_after(InputSeq(1)));
    }

    #[test]
    fn u16_style_wraparound_sequence() {
        // The spec calls out the 65534, 65535, 0 case in W4 scope. With u32
        // semantics the equivalent boundary is at u32::MAX. Verify both ends
        // behave the same way.
        let seqs = [
            InputSeq(u32::MAX - 1),
            InputSeq(u32::MAX),
            InputSeq(0),
            InputSeq(1),
        ];
        for w in seqs.windows(2) {
            assert!(w[1].after(w[0]), "{:?} should be after {:?}", w[1], w[0]);
        }
    }
}
