//! GPU-independent 2D world-unit conventions.

use acacia_core::Resource;

/// Default pixels per world unit.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

/// Project-wide conversion from source pixels to world units, always finite
/// and greater than zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelsPerUnit(f32);

impl PixelsPerUnit {
    /// Construct a [`PixelsPerUnit`] value.
    ///
    /// # Panics
    ///
    /// When `value` is not finite and greater than zero; [`Self::try_new`]
    /// reports the same cases as `None`.
    pub const fn new(value: f32) -> Self {
        match Self::try_new(value) {
            Some(value) => value,
            None => panic!("pixels per unit must be finite and greater than zero"),
        }
    }

    /// Construct a [`PixelsPerUnit`] value, or `None` when `value` is not
    /// finite and greater than zero.
    pub const fn try_new(value: f32) -> Option<Self> {
        if value.is_finite() && value > 0.0 {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Number of source pixels per world unit.
    pub const fn value(&self) -> f32 {
        self.0
    }
}

impl Default for PixelsPerUnit {
    fn default() -> Self {
        Self(DEFAULT_PIXELS_PER_UNIT)
    }
}

impl Resource for PixelsPerUnit {}
