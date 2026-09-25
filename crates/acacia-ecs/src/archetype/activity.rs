use alloc::vec::Vec;

use crate::change_detection::{ChangeCursor, ChangeRead, CHANGE_CHUNK_ROWS};

const WORD_BITS: usize = u64::BITS as usize;

// One bit word per change chunk, so chunk skips line up across both.
const _: () = assert!(CHANGE_CHUNK_ROWS == WORD_BITS);

/// Cursors at which a row last became active or inactive in the hierarchy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowActivation {
    pub(crate) activated: ChangeCursor,
    pub(crate) deactivated: ChangeCursor,
}

/// Per-row activity state of one archetype table.
///
/// A set bit means an ancestor is inactive (activeInHierarchy false while
/// activeSelf may be true). A row's own state is its table's `Disabled`
/// column, so moving a row into or out of a `Disabled` table keeps the bit.
#[derive(Clone, Default)]
pub(crate) struct RowActivity {
    inherited_inactive: Vec<u64>,
    activation: Vec<RowActivation>,
    chunk_max: Vec<RowActivation>,
}

impl RowActivity {
    pub(crate) fn push(&mut self, inherited_inactive: bool, activation: RowActivation) {
        let row = self.activation.len();
        if row.is_multiple_of(WORD_BITS) {
            self.inherited_inactive.push(0);
            self.chunk_max.push(RowActivation::default());
        }
        self.activation.push(activation);
        self.set_bit(row, inherited_inactive);
        self.raise_chunk_max(row, activation);
    }

    pub(crate) fn swap_remove(&mut self, row: usize) {
        let last = self
            .activation
            .len()
            .checked_sub(1)
            .expect("row activity is empty");
        let moved_bit = self.inherited_inactive(last);
        self.set_bit(last, false);
        self.activation.swap_remove(row);
        if row < last {
            self.set_bit(row, moved_bit);
            self.raise_chunk_max(row, self.activation[row]);
        }
        let words = last.div_ceil(WORD_BITS);
        self.inherited_inactive.truncate(words);
        self.chunk_max.truncate(words);
    }

    pub(crate) fn inherited_inactive(&self, row: usize) -> bool {
        assert!(
            row < self.activation.len(),
            "row activity index out of range"
        );
        self.inherited_inactive[row / WORD_BITS] & (1 << (row % WORD_BITS)) != 0
    }

    pub(crate) fn set_inherited_inactive(&mut self, row: usize, inactive: bool) {
        assert!(
            row < self.activation.len(),
            "row activity index out of range"
        );
        self.set_bit(row, inactive);
    }

    pub(crate) fn activation(&self, row: usize) -> RowActivation {
        self.activation[row]
    }

    pub(crate) fn stamp_activated(&mut self, row: usize, cursor: ChangeCursor) {
        self.activation[row].activated = cursor;
        self.raise_chunk_max(row, self.activation[row]);
    }

    pub(crate) fn stamp_deactivated(&mut self, row: usize, cursor: ChangeCursor) {
        self.activation[row].deactivated = cursor;
        self.raise_chunk_max(row, self.activation[row]);
    }

    /// Whether every row of `chunk` has an inactive ancestor.
    pub(crate) fn chunk_inherited_inactive(&self, chunk: usize) -> bool {
        let start = chunk * WORD_BITS;
        let rows = self.activation.len().saturating_sub(start).min(WORD_BITS);
        if rows == 0 {
            return false;
        }
        let mask = if rows == WORD_BITS {
            u64::MAX
        } else {
            (1 << rows) - 1
        };
        self.inherited_inactive[chunk] & mask == mask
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

    fn set_bit(&mut self, row: usize, value: bool) {
        let word = &mut self.inherited_inactive[row / WORD_BITS];
        let bit = 1 << (row % WORD_BITS);
        if value {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }

    fn raise_chunk_max(&mut self, row: usize, activation: RowActivation) {
        let max = &mut self.chunk_max[row / WORD_BITS];
        max.activated = max.activated.max(activation.activated);
        max.deactivated = max.deactivated.max(activation.deactivated);
    }
}

#[cfg(test)]
#[path = "../tests/archetype/activity/mod.rs"]
mod tests;
