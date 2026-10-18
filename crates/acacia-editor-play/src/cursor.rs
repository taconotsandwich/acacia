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

/// The cursor a game asks its window for: whether it shows and how it is
/// held. A game that asks for nothing has the default, a free cursor that
/// shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayCursor {
    pub visible: bool,
    pub lock: PlayCursorLock,
}

impl Default for PlayCursor {
    fn default() -> Self {
        Self {
            visible: true,
            lock: PlayCursorLock::None,
        }
    }
}
