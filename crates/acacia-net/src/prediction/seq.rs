//! Input sequence numbers and wraparound-safe comparison.
//!
//! The number of a script input is the low 32 bits of the fixed step it is sent
//! in, and each input of a script has a later one than the input before it. The
//! server returns the last number it processed with every snapshot of the
//! script.
//!
//! **Wraparound behaviour.** At 60 ticks a second a `u32` wraps after about
//! 2.27 years of uninterrupted play. Comparison is wraparound-safe because
//! long-running servers, soak tests and fuzzers reach the wrap.
//!
//! The comparison treats the difference as a *signed* `i32`: if
//! `(a - b)` wrapped to a positive `i32`, `a` is "after" `b`; if it
//! wrapped to a negative `i32`, `a` is "before" `b`. This is the
//! standard TCP sequence-number-comparison trick (RFC 1323) and is
//! correct as long as no two compared sequence numbers are more than
//! `i32::MAX` apart in the underlying monotonic ordering.

use std::cmp::Ordering;

/// Monotonic sequence number for an input frame.
///
/// Compare with `cmp_wrapping` for wraparound-safe ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct InputSeq(pub u32);

impl InputSeq {
    /// Returns the next sequence number after `self`. Wraps from `u32::MAX`
    /// to `0`.
    pub fn next(self) -> InputSeq {
        InputSeq(self.0.wrapping_add(1))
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

#[cfg(test)]
#[path = "../tests/prediction/seq/mod.rs"]
mod tests;
