//! The value type of `filter`: what is done to a box's whole subtree once it
//! has been drawn.
//!
//! Every operation here reads a drawn subtree and writes a drawn subtree, which
//! is what makes them a list rather than a set of independent longhands: they
//! are applied in the order they were written, each to what the one before it
//! produced. It is also why they belong to the subtree rather than to any box
//! in it -- a blur reads across the boxes, and no per-box arithmetic can stand
//! in for it.

use serde::{Deserialize, Serialize};

use super::ColorOrCurrent;
use crate::dimension::Angle;

/// How far outside its own content a blur reads, as a multiple of its radius.
///
/// A CSS blur radius is a standard deviation, and a Gaussian is spent by three
/// of them: taking more costs surface for a contribution under a thousandth.
const BLUR_REACH: f32 = 3.0;

/// One `<filter-function>`.
///
/// The list is the one CSS states, less the ones this engine has no answer for.
/// Every amount is stored as the multiplier the operation applies, so a
/// percentage and the number it equals compute to the same value and nothing
/// downstream re-reads the spelling.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FilterOp {
    /// Gaussian blur of this standard deviation, in pixels.
    Blur(f32),
    /// Scale the colour by this multiplier; 1 leaves it alone.
    Brightness(f32),
    /// Push the colour away from mid grey by this multiplier; 1 leaves it
    /// alone, 0 flattens everything to grey.
    Contrast(f32),
    /// Drain this fraction of the colour, 1 leaving pure luminance.
    Grayscale(f32),
    /// Scale the alpha by this multiplier.
    Opacity(f32),
    /// Scale the distance from luminance by this multiplier; 0 is greyscale
    /// and above 1 is more colourful than the source.
    Saturate(f32),
    /// Warm sepia tone in `[0, 1]`.
    Sepia(f32),
    /// Color inversion fraction in `[0, 1]`.
    Invert(f32),
    /// Hue rotation angle.
    HueRotate(Angle),
    /// Draw a blurred, offset copy of the subtree's alpha in one colour
    /// beneath the subtree.
    DropShadow(DropShadow),
}

/// What `drop-shadow()` draws beneath a subtree.
///
/// The lengths mean what they do in `box-shadow`, which has neither spread
/// nor inset here: the blur is a radius twice the standard deviation of the
/// Gaussian, not the deviation `blur()` takes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DropShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub color: ColorOrCurrent,
}

impl DropShadow {
    /// The standard deviation of the shadow's Gaussian, in pixels.
    pub fn deviation(self) -> f32 {
        (self.blur_radius * 0.5).max(0.0)
    }
}

impl FilterOp {
    /// How far outside the subtree's own boxes this operation reads.
    ///
    /// Only a blur or a shadow reads anything but the pixel it is at, which is
    /// what makes the surface a filtered subtree needs larger than the
    /// subtree. A shadow lands as far away as its longer offset and spreads
    /// as far again as its blur.
    pub fn reach(self) -> f32 {
        match self {
            Self::Blur(radius) => (radius * BLUR_REACH).max(0.0),
            Self::DropShadow(shadow) => {
                shadow.offset_x.abs().max(shadow.offset_y.abs()) + shadow.deviation() * BLUR_REACH
            }
            Self::Brightness(_)
            | Self::Contrast(_)
            | Self::Grayscale(_)
            | Self::Opacity(_)
            | Self::Saturate(_)
            | Self::Sepia(_)
            | Self::Invert(_)
            | Self::HueRotate(_) => 0.0,
        }
    }
}

/// CSS `filter`: the operations a box's drawn subtree is passed through, in
/// the order they were written.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FilterList(Vec<FilterOp>);

impl FilterList {
    /// The list that does nothing, which is what `none` computes to.
    pub const NONE: Self = Self(Vec::new());

    /// The list of `ops`, in the order they were written.
    pub fn new(ops: Vec<FilterOp>) -> Self {
        Self(ops)
    }

    /// Whether this list does nothing, and so whether a box carrying it has
    /// any reason to be drawn apart from its siblings.
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }

    /// The operations, in the order they were written.
    pub fn ops(&self) -> &[FilterOp] {
        &self.0
    }

    /// How far outside the subtree's own boxes the whole list reads.
    ///
    /// Each operation reads what the one before it wrote, so two blurs reach
    /// further than either of them: the reaches add rather than compete.
    pub fn reach(&self) -> f32 {
        self.0.iter().map(|op| op.reach()).sum()
    }
}
