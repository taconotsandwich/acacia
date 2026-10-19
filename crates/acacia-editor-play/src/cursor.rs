//! The cursor a game asks its window for, which the Game View holds for it
//! while it has the keyboard.

use serde::{Deserialize, Serialize};

/// How a game holds the pointer in its window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum PlayCursorLock {
    #[default]
    None,
    /// Held at its place, as a first-person camera holds it.
    Locked,
    /// Kept inside the window.
    Confined,
}

/// The shape a game asks its window's pointer to take: the engine's window
/// cursor shapes, but for a hidden pointer, which reaches the editor as a
/// cursor that does not show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum PlayCursorIcon {
    /// The platform's own arrow.
    #[default]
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
}

/// The cursor a game asks its window for: whether it shows, how it is held
/// and the shape it takes. A game that asks for nothing has the default, a
/// free arrow that shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayCursor {
    pub visible: bool,
    pub lock: PlayCursorLock,
    pub icon: PlayCursorIcon,
}

impl PlayCursor {
    /// The cursor of a game that asks for nothing.
    pub const FREE: Self = Self {
        visible: true,
        lock: PlayCursorLock::None,
        icon: PlayCursorIcon::Default,
    };

    /// Whether the game holds the cursor from the user: keeps it in place
    /// or in its window, or hides it. A shape alone holds nothing.
    pub fn is_held(&self) -> bool {
        !self.visible || self.lock != PlayCursorLock::None
    }
}

impl Default for PlayCursor {
    fn default() -> Self {
        Self::FREE
    }
}
