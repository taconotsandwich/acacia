//! GPU-independent 2D world-unit conventions.

use acacia_core::Resource;

/// Default pixels per world unit.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

/// Project-wide conversion from source pixels to world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelsPerUnit(pub f32);

impl Default for PixelsPerUnit {
    fn default() -> Self {
        Self(DEFAULT_PIXELS_PER_UNIT)
    }
}

impl Resource for PixelsPerUnit {}
