//! The value type of `mix-blend-mode`: how a box's drawn subtree is laid onto
//! what lies beneath it.
//!
//! Blending is a question about two colours at once -- the subtree's and the
//! backdrop's -- so it belongs to the subtree as a whole, like a filter, rather
//! than to any one box in it: two overlapping children of a multiplied box are
//! drawn over each other first and multiplied onto the backdrop once.

use serde::{Deserialize, Serialize};

/// CSS `<blend-mode>`, plus `plus-lighter`, which `mix-blend-mode` also takes.
///
/// The variants are the ones the compositing specification names, in its
/// order; what each one computes is that specification's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlendMode {
    /// Lay the subtree over the backdrop, which is what an unblended box does.
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    /// Add the two, clamped: what a cross-fade between two layers sums to.
    PlusLighter,
}
