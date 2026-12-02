//! The value type of the masking longhands.
//!
//! Masking is one question -- how much of what a subtree drew survives -- asked
//! of an image the author names. The image itself is spelled and resolved
//! exactly as a background image is, so nothing about naming it lives here;
//! only the choice of which of its channels answers the question does.

use serde::{Deserialize, Serialize};

/// CSS `mask-mode`: which channel of a mask image decides how much of the
/// masked subtree reaches the screen.
///
/// The mask is read once for the subtree rather than once per box in it, which
/// is what makes a mask different from painting each box through its own
/// alpha: two overlapping boxes under one half-transparent mask show the pair
/// at half strength, not each of them separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MaskMode {
    /// Let the source decide, which is the CSS initial value. What it decides
    /// depends on what the source is, so it is resolved where the source is
    /// known rather than here.
    #[default]
    MatchSource,
    /// Read the mask's alpha: where the mask is transparent the subtree is
    /// gone, and its colours are ignored.
    Alpha,
    /// Read the mask's brightness: a white mask keeps the subtree, a black one
    /// removes it, and its own alpha still counts, so a transparent white mask
    /// removes as much as an opaque black one.
    Luminance,
}

/// CSS `mask-clip`: which box, if any, clips the mask painting area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MaskClip {
    #[default]
    BorderBox,
    PaddingBox,
    ContentBox,
    NoClip,
}
