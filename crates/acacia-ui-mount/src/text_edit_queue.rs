//! Queue of native Edit menu commands addressed to focused UI text fields.

use acacia_ecs::Resource;
use acacia_window::WindowId;

/// A text editing command addressed to a window's focused text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UITextEditCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Per-frame queue of native Edit menu commands consumed by UI input routing.
#[derive(Clone, Debug, Default)]
pub struct UITextEditQueue {
    pending: Vec<(WindowId, UITextEditCommand)>,
}

impl Resource for UITextEditQueue {}

impl UITextEditQueue {
    pub fn push(&mut self, window: WindowId, command: UITextEditCommand) {
        self.pending.push((window, command));
    }

    pub fn drain(&mut self) -> impl Iterator<Item = (WindowId, UITextEditCommand)> + '_ {
        self.pending.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}
