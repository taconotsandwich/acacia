//! Engine-only seal traits for `acacia-rendering2d-script`.

/// Seal preventing game code from implementing extension traits in this crate.
pub trait Sealed {}

impl Sealed for acacia_render2d::Camera2D {}
