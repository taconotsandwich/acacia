//! Bounded undo and redo for one text field.
//!
//! A transaction is a run of edits a single undo takes back. What joins a run
//! is decided by the edits themselves and nothing else -- no clock, no idle
//! timer -- so the same keystrokes always produce the same history: ordinary
//! typing joins ordinary typing while the caret carries on from where the last
//! character left it, deletion joins deletion the same way, and anything that
//! arrives whole (a paste, a replaced selection, an IME's committed word)
//! stands alone.

use std::collections::VecDeque;

use super::TextSelection;

/// How many transactions one field keeps. Old ones fall off the far end, so a
/// long session cannot grow the history without bound.
pub const TEXT_UNDO_DEPTH: usize = 64;

/// One committed state of a field: its text, and where the selection stood.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditSnapshot {
    pub text: String,
    pub selection: TextSelection,
}

impl TextEditSnapshot {
    pub fn new(text: impl Into<String>, selection: TextSelection) -> Self {
        Self {
            text: text.into(),
            selection,
        }
    }
}

/// What kind of edit produced a state, and so whether the next one may join it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEditKind {
    /// Characters arriving one keystroke at a time.
    Typing,
    /// Backspace or delete removing what nothing selected.
    Deleting,
    /// An edit that arrives whole: a paste, a replaced selection, or text an
    /// IME committed. It is never joined to what came before or after.
    Atomic,
}

impl TextEditKind {
    /// Whether a run of this kind may absorb the next edit of the same kind.
    fn coalesces(self) -> bool {
        match self {
            TextEditKind::Typing | TextEditKind::Deleting => true,
            TextEditKind::Atomic => false,
        }
    }
}

/// One field's undo and redo stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEditHistory {
    /// States to go back to, oldest first.
    undo: VecDeque<TextEditSnapshot>,
    /// States a step back left behind, in the order they were left.
    redo: VecDeque<TextEditSnapshot>,
    /// The open run: what kind of edit it is made of, and the caret the last
    /// of them left behind. An edit of the same kind starting from that same
    /// caret continues the run instead of opening a transaction of its own.
    open: Option<(TextEditKind, usize)>,
    limit: usize,
}

impl Default for TextEditHistory {
    fn default() -> Self {
        Self::with_depth(TEXT_UNDO_DEPTH)
    }
}

impl TextEditHistory {
    /// A history keeping at most `depth` transactions. A depth of zero keeps
    /// none, so nothing can be undone.
    pub fn with_depth(depth: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            open: None,
            limit: depth,
        }
    }

    /// Whether a step back would find anything.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether a step forward would find anything.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Record the state an edit is about to replace.
    ///
    /// `after` is the caret the edit leaves behind, which is what the next edit
    /// of the same kind has to start from to continue this run.
    pub fn record(&mut self, before: &TextEditSnapshot, after: usize, kind: TextEditKind) {
        // Editing after a step back abandons the way forward: what was undone
        // is no longer a state this field could return to.
        self.redo.clear();
        let continues = kind.coalesces() && self.open == Some((kind, before.selection.caret()));
        if !continues {
            self.undo.push_back(before.clone());
            while self.undo.len() > self.limit {
                self.undo.pop_front();
            }
        }
        self.open = kind.coalesces().then_some((kind, after));
    }

    /// Close the open run, so the next edit starts a transaction of its own.
    /// Focus leaving the field ends what was being typed into it.
    pub fn seal(&mut self) {
        self.open = None;
    }

    /// Step back, handing `current` to the way forward.
    pub fn undo(&mut self, current: TextEditSnapshot) -> Option<TextEditSnapshot> {
        let previous = self.undo.pop_back()?;
        self.redo.push_back(current);
        self.open = None;
        Some(previous)
    }

    /// Step forward again, handing `current` back to the way back.
    pub fn redo(&mut self, current: TextEditSnapshot) -> Option<TextEditSnapshot> {
        let next = self.redo.pop_back()?;
        self.undo.push_back(current);
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
        self.open = None;
        Some(next)
    }
}
