use alloc::vec::Vec;

use crate::change_detection::{CHANGE_CHUNK_ROWS, ChangeCursor, ChangeRead};

const WORD_BITS: usize = u64::BITS as usize;

// One bit word per change chunk, so chunk skips line up across both.
const _: () = {
    assert!(CHANGE_CHUNK_ROWS == WORD_BITS);
};

/// Cursors at which a row, or a component on it, last became active or
/// inactive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowActivation {
    pub(crate) activated: ChangeCursor,
    pub(crate) deactivated: ChangeCursor,
}

/// Per-row activity of one archetype table, or of one component column in it.
///
/// A set bit makes the row inactive for this track's reason. The table's
/// track sets it for an inactive ancestor (activeInHierarchy false while
/// activeSelf may be true); a row's own state is its table's `Disabled`
/// column, so moving a row into or out of a `Disabled` table keeps the bit. A
/// column's track sets it for a disabled component. The stamps record when
/// the row, or for a column the row and its component together, last became
/// active or inactive.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct ActivityBits {
    inactive: Vec<u64>,
    activation: Vec<RowActivation>,
    chunk_max: Vec<RowActivation>,
    /// No chunk's maximum is past this one.
    max: RowActivation,
}

impl ActivityBits {
    pub(crate) fn push(&mut self, inactive: bool, activation: RowActivation) {
        let row = self.activation.len();
        if row.is_multiple_of(WORD_BITS) {
            self.inactive.push(0);
            self.chunk_max.push(RowActivation::default());
        }
        self.activation.push(activation);
        // A bit past the last row is clear.
        if inactive {
            self.set_bit(row, true);
        }
        self.raise_chunk_max(row, activation);
    }

    pub(crate) fn swap_remove(&mut self, row: usize) {
        let last = self.activation.len().checked_sub(1).expect("row activity is empty");
        let moved_bit = self.inactive(last);
        self.set_bit(last, false);
        self.activation.swap_remove(row);
        if row < last {
            self.set_bit(row, moved_bit);
            self.raise_chunk_max(row, self.activation[row]);
        }
        if last.is_multiple_of(WORD_BITS) {
            self.inactive.pop();
            self.chunk_max.pop();
        }
    }

    pub(crate) fn inactive(&self, row: usize) -> bool {
        assert!(row < self.activation.len(), "row activity index out of range");
        self.inactive[row / WORD_BITS] & (1 << (row % WORD_BITS)) != 0
    }

    pub(crate) fn set_inactive(&mut self, row: usize, inactive: bool) {
        assert!(row < self.activation.len(), "row activity index out of range");
        self.set_bit(row, inactive);
    }

    pub(crate) fn set_enabled(
        &mut self,
        row: usize,
        enabled: bool,
        row_active: bool,
        cursor: ChangeCursor,
        enableable: bool,
    ) -> bool {
        if !enableable {
            return false;
        }
        self.set_inactive(row, !enabled);
        if row_active {
            self.stamp(row, enabled, cursor);
        }
        true
    }

    pub(crate) fn activation(&self, row: usize) -> RowActivation {
        self.activation[row]
    }

    /// Record that the row just became active or inactive.
    pub(crate) fn stamp(&mut self, row: usize, active: bool, cursor: ChangeCursor) {
        let activation = &mut self.activation[row];
        if active {
            activation.activated = cursor;
        } else {
            activation.deactivated = cursor;
        }
        self.raise_chunk_max(row, self.activation[row]);
    }

    #[inline]
    pub(crate) fn inactive_word(&self, chunk: usize) -> u64 {
        self.inactive[chunk]
    }

    /// Whether every row of `chunk` is inactive.
    pub(crate) fn chunk_inactive(&self, chunk: usize) -> bool {
        let start = chunk * WORD_BITS;
        let rows = self.activation.len().saturating_sub(start).min(WORD_BITS);
        if rows == 0 {
            return false;
        }
        let mask = if rows == WORD_BITS { u64::MAX } else { (1 << rows) - 1 };
        self.inactive[chunk] & mask == mask
    }

    /// Whether any row of `chunk` is inactive.
    pub(crate) fn chunk_any_inactive(&self, chunk: usize) -> bool {
        self.inactive.get(chunk).is_some_and(|word| *word != 0)
    }

    pub(crate) fn activated_chunk_may_match(&self, chunk: usize, read: ChangeRead) -> bool {
        self.chunk_max
            .get(chunk)
            .is_some_and(|max| max.activated > read.after())
    }

    pub(crate) fn deactivated_chunk_may_match(&self, chunk: usize, read: ChangeRead) -> bool {
        self.chunk_max
            .get(chunk)
            .is_some_and(|max| max.deactivated > read.after())
    }

    /// Whether any row can have become active inside `read`.
    pub(crate) fn activated_may_match(&self, read: ChangeRead) -> bool {
        self.max.activated > read.after()
    }

    /// Whether any row can have become inactive inside `read`.
    pub(crate) fn deactivated_may_match(&self, read: ChangeRead) -> bool {
        self.max.deactivated > read.after()
    }

    fn set_bit(&mut self, row: usize, value: bool) {
        let word = &mut self.inactive[row / WORD_BITS];
        let bit = 1 << (row % WORD_BITS);
        if value {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }

    fn raise_chunk_max(&mut self, row: usize, activation: RowActivation) {
        if activation == RowActivation::default() {
            return;
        }
        for max in [&mut self.chunk_max[row / WORD_BITS], &mut self.max] {
            max.activated = max.activated.max(activation.activated);
            max.deactivated = max.deactivated.max(activation.deactivated);
        }
    }
}

#[cfg(test)]
#[path = "../tests/archetype/activity/mod.rs"]
mod tests;

#[cfg(kani)]
#[path = "../proofs/activity.rs"]
pub(crate) mod proofs;
