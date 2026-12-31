//! The way a screen is turned, and the set of ways a window lets it turn.

use std::ops::BitOr;

/// The way a window's screen is turned, named by where the top edge of the
/// device points as the user holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenOrientation {
    /// Upright: taller than wide, the device's top edge up.
    Portrait,
    /// Taller than wide, the device's top edge down.
    PortraitUpsideDown,
    /// Wider than tall, the device turned a quarter counter-clockwise from
    /// portrait, so its top edge points left.
    LandscapeLeft,
    /// Wider than tall, the device turned a quarter clockwise from portrait,
    /// so its top edge points right.
    LandscapeRight,
}

/// A set of [`ScreenOrientation`]s: the ways a window lets its screen turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenOrientations(u8);

impl ScreenOrientations {
    /// No orientation. A window refuses it as the set it may turn to.
    pub const NONE: Self = Self(0);
    pub const PORTRAIT: Self = Self(1);
    pub const PORTRAIT_UPSIDE_DOWN: Self = Self(2);
    pub const LANDSCAPE_LEFT: Self = Self(4);
    pub const LANDSCAPE_RIGHT: Self = Self(8);
    /// Every orientation: the screen turns freely.
    pub const ALL: Self = Self(15);

    /// The set as bits, one per orientation.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The set `bits` names, or `None` when a bit names no orientation.
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Whether every orientation of `orientations` is in this set.
    pub const fn contains(self, orientations: Self) -> bool {
        self.0 & orientations.0 == orientations.0
    }
}

impl Default for ScreenOrientations {
    fn default() -> Self {
        Self::ALL
    }
}

impl BitOr for ScreenOrientations {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// The orientation a surface of `width` by `height` stands in when its
/// platform does not say how the screen is turned: landscape when it is at
/// least as wide as it is tall, portrait otherwise.
pub fn orientation_of_size(width: u32, height: u32) -> ScreenOrientation {
    if width >= height {
        ScreenOrientation::LandscapeLeft
    } else {
        ScreenOrientation::Portrait
    }
}

/// The set that holds only `orientation`.
pub fn orientations_of(orientation: ScreenOrientation) -> ScreenOrientations {
    match orientation {
        ScreenOrientation::Portrait => ScreenOrientations::PORTRAIT,
        ScreenOrientation::PortraitUpsideDown => ScreenOrientations::PORTRAIT_UPSIDE_DOWN,
        ScreenOrientation::LandscapeLeft => ScreenOrientations::LANDSCAPE_LEFT,
        ScreenOrientation::LandscapeRight => ScreenOrientations::LANDSCAPE_RIGHT,
    }
}

#[cfg(test)]
#[path = "tests/orientation.rs"]
mod tests;
