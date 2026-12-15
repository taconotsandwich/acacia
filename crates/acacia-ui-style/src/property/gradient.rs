//! The value of `background-image`, and the gradient one of its forms carries.
//!
//! `background-image` is one property with two unrelated payloads: a catalog
//! key naming pixels somebody else produced, and a gradient the engine draws
//! itself. They are one enum rather than two properties because CSS gives an
//! element one background image and the cascade must be able to replace either
//! with the other; a rule that sets a gradient over a rule that set a url has
//! to leave no url behind.
//!
//! What is stored is the authored gradient, resolved no further than the
//! cascade can resolve it. A stop's position is a length or a percentage of a
//! colour line whose length depends on the element's box, and a radial
//! gradient's centre is a position in that same box, so neither can be reduced
//! to a number until layout has run. Paint resolves them once it knows the box
//! and hands the result to `acacia-ui-paint`'s normalizer.

use acacia_core::Color;
use acacia_ui_api::UIRadialGradientShape;
use serde::{Deserialize, Serialize};

use crate::dimension::Angle;

use super::{BackgroundPosition, LengthPercentage};

/// Which way a linear gradient's colour line points, as CSS lets an author
/// say it.
///
/// A side is an angle and is stored as one; a corner is not. `to top right`
/// means "perpendicular to the diagonal", which is a different angle in a wide
/// box than in a tall one, so the corner is carried as a corner and becomes an
/// angle only where the box is known.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LinearDirection {
    /// An authored angle, or the angle a named side works out to. Zero points
    /// up and the angle turns clockwise, as CSS measures it.
    Angle(Angle),
    /// A named corner: the colour line runs towards it, at whatever angle
    /// makes the line through the two neighbouring corners perpendicular.
    Corner { right: bool, bottom: bool },
}

/// Where a gradient's colour line runs, in the terms the author wrote it in.
///
/// The extent keywords (`closest-side` and its three companions) and explicit
/// radii are absent: every gradient here ends at the farthest corner of the box
/// it paints, which is CSS's default and the one extent the rasterizer's ramp
/// is built for. A gradient that named another extent is refused by the grammar
/// rather than silently painted at this one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum GradientGeometry {
    /// A line across the box, pointing the way `direction` says.
    Linear { direction: LinearDirection },
    /// A line from `center` outwards to the farthest corner.
    Radial {
        shape: UIRadialGradientShape,
        center: BackgroundPosition,
    },
    /// A line that sweeps once around `center`, starting at `from`.
    ///
    /// The colour line is one turn long and needs no box to say so, so every
    /// stop of a conic gradient is a percentage of a turn: an authored angle is
    /// stored as the share of a turn it is, and the grammar refuses a length.
    Conic { from: Angle, center: BackgroundPosition },
}

/// One authored colour stop.
///
/// An absent position is not a missing value to be defaulted here: CSS spreads
/// a run of unplaced stops evenly between the placed ones on either side of it,
/// which cannot be decided one stop at a time. The absence is carried through
/// to normalization, which sees the whole list.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub color: Color,
    pub position: Option<LengthPercentage>,
}

/// The colour space a gradient or `color-mix()` interpolates its stops in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GradientColorSpace {
    #[default]
    Srgb,
    SrgbLinear,
    Oklab,
    Oklch,
    Hsl,
    Hwb,
}

/// How hue angles interpolate across a polar colour space (`oklch`, `hsl`, `hwb`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HueInterpolation {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// An authored gradient: where its colour line runs, and the colours along it.
///
/// The stop list is never shortened or reordered here. Two stops are the
/// fewest a gradient can be written with, and the grammar enforces that; there
/// is no most, because a stop costs a list entry and the rasterized ramp is one
/// fixed-width row however many stops produced it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    pub geometry: GradientGeometry,
    pub stops: Vec<GradientStop>,
    pub repeating: bool,
    #[serde(default)]
    pub color_space: GradientColorSpace,
    #[serde(default)]
    pub hue_interpolation: HueInterpolation,
}

/// The computed value of `background-image`, and of `mask-image`, which is
/// spelled the same way.
///
/// `None` is the initial value and is not an empty url: an element with no
/// background image and an element whose url happened to be empty were the same
/// value while this was a string, and only one of them should paint nothing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum BackgroundImage {
    /// No background image. The initial value, spelled `none`.
    #[default]
    None,
    /// A catalog key: what `url(...)` names.
    Url(String),
    /// A gradient the engine rasterizes for itself.
    Gradient(Gradient),
}

impl BackgroundImage {
    /// The catalog key this value names, or `""` when it names none.
    ///
    /// The empty string stands for "no image" for the same reason the paint
    /// path already treats it that way: a batch is only opened for a source
    /// that has a key, so a caller that resolves images can ask one question
    /// instead of matching on a variant it has no other use for.
    pub fn url(&self) -> &str {
        match self {
            Self::Url(key) => key.as_str(),
            Self::None | Self::Gradient(_) => "",
        }
    }

    /// The gradient this value carries, when it is one.
    pub fn gradient(&self) -> Option<&Gradient> {
        match self {
            Self::Gradient(gradient) => Some(gradient),
            Self::None | Self::Url(_) => None,
        }
    }
}
