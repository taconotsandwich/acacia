use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

use serde::{Deserialize, Serialize};

/// Bitmask selecting which of the 32 physics collision layers participate in a
/// physics query.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhysicsLayerMask(pub u32);

impl PhysicsLayerMask {
    /// Empty mask (matches no layers).
    pub const NONE: Self = Self(0);
    /// Full mask (matches all 32 layers).
    pub const ALL: Self = Self(u32::MAX);
    /// Default layer mask (bit 0).
    pub const DEFAULT: Self = Self(1);

    /// Construct a layer mask from raw layer bits.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Return the raw 32-bit layer bitmask.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl Default for PhysicsLayerMask {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<u32> for PhysicsLayerMask {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<PhysicsLayerMask> for u32 {
    fn from(mask: PhysicsLayerMask) -> Self {
        mask.0
    }
}

impl BitOr for PhysicsLayerMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for PhysicsLayerMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for PhysicsLayerMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for PhysicsLayerMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for PhysicsLayerMask {
    type Output = Self;

    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}
