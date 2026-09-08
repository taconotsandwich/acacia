//! The value types of the `touch-action` longhand.
//!
//! They are grouped here because they are one concern: which gestures an
//! author permits on an element, and what the recognizers read back after
//! the values along an ancestor chain have been intersected.

use serde::{Deserialize, Serialize};

/// CSS `touch-action`: the gestures an author lets a pointer drive on an
/// element. The closed set is the three single permissions, the combinations
/// that name more than one of them, and the three shorthands `auto`, `none`
/// and `manipulation`. The variant keeps the authored spelling; what it
/// permits is read through [`TouchAction::permissions`], so no consumer
/// re-derives the meaning of a spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchAction {
    Auto,
    None,
    Manipulation,
    PanX,
    PanY,
    PinchZoom,
    PanXPanY,
    PanXPinchZoom,
    PanYPinchZoom,
    PanXPanYPinchZoom,
}

impl TouchAction {
    /// What this value permits.
    ///
    /// `auto` and `manipulation` permit everything this engine recognizes:
    /// `manipulation` differs from `auto` in CSS only by excluding
    /// double-tap zoom, which no gesture here implements.
    pub const fn permissions(self) -> TouchActionPermissions {
        let (pan_x, pan_y, pinch) = match self {
            Self::Auto | Self::Manipulation | Self::PanXPanYPinchZoom => (true, true, true),
            Self::None => (false, false, false),
            Self::PanX => (true, false, false),
            Self::PanY => (false, true, false),
            Self::PinchZoom => (false, false, true),
            Self::PanXPanY => (true, true, false),
            Self::PanXPinchZoom => (true, false, true),
            Self::PanYPinchZoom => (false, true, true),
        };
        TouchActionPermissions {
            pan_x,
            pan_y,
            pinch,
        }
    }
}

/// The gestures a pointer may drive at one point in the tree.
///
/// `touch-action` does not inherit; a gesture is permitted only where the
/// element it starts on and every ancestor above it permit it, so a policy is
/// the intersection of the values along that chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchActionPermissions {
    pan_x: bool,
    pan_y: bool,
    pinch: bool,
}

impl TouchActionPermissions {
    /// Every gesture permitted, the state of a chain that authored nothing.
    pub const ALL: Self = Self {
        pan_x: true,
        pan_y: true,
        pinch: true,
    };

    /// No gesture permitted.
    pub const NONE: Self = Self {
        pan_x: false,
        pan_y: false,
        pinch: false,
    };

    /// What both policies permit.
    pub const fn intersect(self, other: Self) -> Self {
        Self {
            pan_x: self.pan_x && other.pan_x,
            pan_y: self.pan_y && other.pan_y,
            pinch: self.pinch && other.pinch,
        }
    }

    /// Whether a pointer may pan horizontally.
    pub const fn pan_x(self) -> bool {
        self.pan_x
    }

    /// Whether a pointer may pan vertically.
    pub const fn pan_y(self) -> bool {
        self.pan_y
    }

    /// Whether two contacts may pinch.
    pub const fn pinch(self) -> bool {
        self.pinch
    }
}

impl Default for TouchActionPermissions {
    fn default() -> Self {
        Self::ALL
    }
}
