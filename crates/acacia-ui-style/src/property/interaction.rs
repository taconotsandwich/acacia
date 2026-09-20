//! The value types of the interaction longhands.
//!
//! `pointer-events`, `user-select` and `cursor` are one concern: what a
//! pointer may do over a box and what it looks like while it is there. Each
//! answers a question routing asks before it does anything else -- may this
//! box be hit, may a selection start here, what shape does the pointer take --
//! so they are stated together rather than among the box longhands they were
//! written beside.

use serde::{Deserialize, Serialize};

/// Whether a control paints its built-in decoration. `None` leaves its box
/// and authored children visible, and preserves input, focus and semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    Auto,
    None,
}

/// Which of a box and its descendants the pointer may hit.
///
/// The four values are one policy, not two independent switches: a box states
/// whether it catches the pointer itself and whether what it contains may. A
/// box that catches nothing and lets its children through is `BoxNone`, which
/// is what a decorative overlay wants; `BoxOnly` is the reverse, a box that
/// answers for everything drawn inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerEvents {
    Auto,
    None,
    BoxOnly,
    BoxNone,
}

impl PointerEvents {
    /// Whether the box itself is hit-testable.
    pub const fn hits_box(self) -> bool {
        matches!(self, PointerEvents::Auto | PointerEvents::BoxOnly)
    }

    /// Whether what the box contains may be hit-tested.
    pub const fn hits_children(self) -> bool {
        matches!(self, PointerEvents::Auto | PointerEvents::BoxNone)
    }
}

/// What a pointer may select in a box.
///
/// `Auto` is what the content is: text a control holds is selectable, and
/// anything else has nothing to select. `Text` states that selection outright,
/// `All` takes the whole value in one press, and `None` refuses to start or
/// grow a selection at all -- a field still seats its caret, because refusing
/// selection is not refusing editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserSelect {
    Auto,
    None,
    Text,
    All,
}

/// CSS `cursor`: the shape the pointer takes over an element.
///
/// `Auto` is the absence of a preference rather than a shape: an element that
/// states it leaves the pointer as the platform draws it. `CursorNone` spells
/// CSS's `none`, which hides the pointer, and is a decision like any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cursor {
    Auto,
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    Wait,
    Progress,
    Help,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ColResize,
    RowResize,
    CursorNone,
}
