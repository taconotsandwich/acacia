//! The value types of the replaced-image longhands.
//!
//! They are grouped here because they are one concern: how the pixels a
//! replaced element presents are sized inside the box layout gave it. What the
//! pixels are -- a catalog image an `<img>` names, or the surface a package
//! attached to the element -- is not a style question and is settled elsewhere.

use serde::{Deserialize, Serialize};

/// CSS `object-fit`: how a replaced element's own image is sized inside its
/// content box.
///
/// The variants are the whole vocabulary of fitting in this engine.
/// `background-size: cover` and `contain` mean exactly [`ObjectFit::Cover`] and
/// [`ObjectFit::Contain`] and are resolved by the same code, so a background
/// image and a replaced image can never disagree about what covering is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ObjectFit {
    /// Stretch to the box, ignoring the source's own proportions. The CSS
    /// initial value, and what every image in this engine did before fitting
    /// existed.
    #[default]
    Fill,
    /// The largest box with the source's proportions that fits inside: the
    /// whole image is shown and the box may be left uncovered.
    Contain,
    /// The smallest box with the source's proportions that covers: no gap is
    /// left and the image may run past the box, which clips it.
    Cover,
    /// The source's own pixel size, neither scaled up nor down.
    None,
    /// The smaller of `none` and `contain`: never enlarged, shrunk only as far
    /// as fitting requires.
    ScaleDown,
}

/// CSS `image-rendering`: how an image's texels are filtered when the box it
/// paints into is not the image's own pixel size.
///
/// The two variants are a sampler policy, nothing more. Neither one touches the
/// pixels a source uploaded: an asset scaled smoothly on one element and
/// pixelated on another is one upload sampled two ways, so the policy can never
/// cost a second copy of an image or disturb a dynamic source's frame cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageRendering {
    /// Filter linearly: the initial value, and what every image did before this
    /// property existed. `auto` spells it too, since this engine's automatic
    /// choice is exactly linear filtering.
    #[default]
    Smooth,
    /// Take the nearest texel, so an enlarged image shows its pixels as
    /// squares. What pixel art asks for.
    Pixelated,
}
