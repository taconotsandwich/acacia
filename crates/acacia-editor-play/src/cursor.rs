//! The cursor the game asks its window for, reported to the editor so the
//! Game View holds and hides its pointer as a built game's window does.

use acacia_core::CursorLockMode;
use acacia_window::CursorIcon;
use serde::{Deserialize, Serialize};

/// The cursor the game asks its window for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayCursor {
    pub visible: bool,
    pub lock: CursorLockMode,
    pub icon: CursorIcon,
}

impl PlayCursor {
    /// A visible, unlocked arrow: what a window has when the game asked for nothing.
    pub const FREE: Self = Self {
        visible: true,
        lock: CursorLockMode::None,
        icon: CursorIcon::Default,
    };

    /// Whether the game holds the pointer, either by locking/confining it or by hiding it.
    pub fn is_held(self) -> bool {
        !self.visible || self.lock != CursorLockMode::None
    }
}

impl Default for PlayCursor {
    fn default() -> Self {
        Self::FREE
    }
}
