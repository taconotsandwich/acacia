//! What a mounted instance remembers about the interactions in flight on it.
//!
//! Input reads each frame's pointers and keys and decides what they mean, but
//! a drag, a gesture or a typed field outlives the frame that started it, and
//! the tree that holds it is the mounted instance. The state lives here, beside
//! the instance that stores it; what it means stays with input.

use acacia_ui_api::{UiElementId, UiPointerFacts, UiPointerId};
use acacia_ui_text::TextSelection;

/// What one canvas's drag is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DragState {
    /// Nothing is being carried.
    #[default]
    Resting,
    /// A pointer is down on a drag source and has not yet travelled far enough
    /// to be carrying it.
    Pressed {
        pointer: UiPointerId,
        /// Element the press landed on, or the nearest drag source above it.
        source: u32,
        /// Where the press landed, in logical window units.
        origin: [f32; 2],
    },
    /// A drag is in flight.
    Dragging {
        /// Element the drag started from.
        source: u32,
        /// The compatible drop target under the pointer, when it is over one.
        target: Option<u32>,
        /// Where the pointer was last seen, holding no movement of its own, so
        /// a drag the window stops reporting still cancels where it left off.
        facts: UiPointerFacts,
    },
}

/// The focused field someone has typed into, and the text its binding asked it
/// to show since.
///
/// Typing into a Slint field ends its binding, and the field takes its bound
/// text again only while it is not focused, so what a person typed -- and
/// committed -- stays as they typed it until they leave the field. A binding
/// written meanwhile waits here instead of replacing it. A focused field
/// nobody has typed into still follows its binding, as Slint's does.
pub(crate) struct TypedField {
    pub control: u32,
    pub bound: Option<String>,
}

/// A field whose selection something moved since selection changes were last
/// published, and where the selection stood before the first move.
///
/// A selection is published once for all the moves between two flushes, and
/// only when it ends somewhere other than where it started. One an edit moved
/// is not published at all: the text change the edit publishes already says
/// the caret went with the text.
pub(crate) struct PendingTextSelection {
    pub control: u32,
    pub id: UiElementId,
    pub before: TextSelection,
    pub edited: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SplitGrab {
    pub pointer: UiPointerId,
    pub element: UiElementId,
    pub offset: f32,
}
