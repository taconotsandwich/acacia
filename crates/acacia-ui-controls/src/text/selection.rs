use std::ops::Range;

use acacia_ui_text::TextAffinity;

use super::clamp_grapheme_boundary;

/// What an editable control has selected, and where its caret is.
///
/// One state covers both: a caret is a selection whose two ends coincide. The
/// anchor is the end a drag or a shifted key leaves where it was, the focus is
/// the end that moves and where the caret paints, and the affinity says which
/// visual place the focus occupies when a soft wrap makes one byte offset stand
/// for two. Offsets are UTF-8 byte positions in the control's committed text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextSelection {
    anchor: usize,
    focus: usize,
    affinity: TextAffinity,
}

impl TextSelection {
    /// A caret at `offset` with nothing selected.
    pub const fn collapsed(offset: usize) -> Self {
        Self {
            anchor: offset,
            focus: offset,
            affinity: TextAffinity::Downstream,
        }
    }

    /// A selection from `anchor` to `focus`. The two may arrive in either
    /// order: a selection dragged leftwards has its focus before its anchor.
    pub const fn new(anchor: usize, focus: usize, affinity: TextAffinity) -> Self {
        Self {
            anchor,
            focus,
            affinity,
        }
    }

    /// The end that stays put while the other moves.
    pub const fn anchor(self) -> usize {
        self.anchor
    }

    /// The end that moves, and where the caret paints.
    pub const fn caret(self) -> usize {
        self.focus
    }

    /// Which visual place the caret occupies at a soft-wrap boundary.
    pub const fn affinity(self) -> TextAffinity {
        self.affinity
    }

    /// The selected bytes, in ascending order.
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus)
    }

    /// Whether this is a plain caret rather than a range.
    pub const fn is_empty(self) -> bool {
        self.anchor == self.focus
    }

    /// Move the caret to `offset`. `extend` keeps the anchor, growing or
    /// shrinking the selection; otherwise both ends land on `offset`.
    pub fn place(&mut self, offset: usize, affinity: TextAffinity, extend: bool) {
        self.focus = offset;
        self.affinity = affinity;
        if !extend {
            self.anchor = offset;
        }
    }

    /// Snap both ends to extended grapheme-cluster boundaries of `text` and
    /// inside its length, so a selection survives text that changed under it.
    pub fn clamped(self, text: &str) -> Self {
        Self {
            anchor: clamp_grapheme_boundary(text, self.anchor),
            focus: clamp_grapheme_boundary(text, self.focus),
            affinity: self.affinity,
        }
    }
}
