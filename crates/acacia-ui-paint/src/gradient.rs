//! A gradient in the one form paint can store, hash and rasterize.
//!
//! `acacia-ui-api`'s `UiGradient` is the description of a gradient and stays
//! the only one: it is what an author writes and what crosses the ABI. It is
//! also arena-backed (`UiSliceRef<UiGradientStop>`) and states its positions in
//! units -- `em`, `rem`, `vw` -- that only a font size and a viewport can
//! resolve, so paint can neither hold one nor read one. What lives here is that
//! record's *normalized* form: the same gradient with its positions already
//! resolved to fractions, then ordered, completed and clamped, so it can be
//! hashed into a cache key and turned into texels.
//!
//! The vocabulary that needs no resolution is reused rather than restated. An
//! angle is a [`UiAngle`] and a radial shape is a [`UiRadialGradientShape`],
//! spelled exactly as the ABI spells them; only the values that had to be
//! resolved against something paint cannot see arrive here already resolved.

use acacia_ui_api::{UiAngle, UiRadialGradientShape};

mod image;
mod line;
mod normalize;
mod ramp;

pub use image::UiGradientImage;
pub use line::GradientLine;
pub use ramp::{RAMP_WIDTH, UiGradientRamps};

/// One authored colour stop, as paint receives it.
///
/// `position` is a fraction of the gradient's colour line, and is `None` for a
/// stop the author left unplaced. Whoever builds this has already resolved the
/// authored length against that line, because `px` needs the line's length and
/// `em`, `rem` and the viewport units need a font size and a viewport -- none
/// of which paint has. A resolved fraction is total, so nothing downstream has
/// to carry a failure case for a unit it could not resolve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    /// Un-premultiplied linear RGBA, like every other draw-list color.
    pub color: [f32; 4],
    /// Where the stop sits on the colour line, or `None` when the author left
    /// it to be distributed.
    pub position: Option<f32>,
}

/// One stop of a [`NormalizedGradient`]: always placed, never out of order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedStop {
    /// Un-premultiplied linear RGBA, every channel in `0..=1`.
    pub color: [f32; 4],
    /// Position on the colour line, in `0..=1`.
    pub position: f32,
}

/// Where a gradient's colour line runs inside the box it paints.
///
/// This is the half of a gradient that the ramp key excludes: it is resolved
/// per instance against the element's own box, so two elements that differ only
/// here still share one rasterized ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientGeometry {
    /// A line across the box at `angle`, measured as CSS measures it.
    Linear { angle: UiAngle },
    /// A line from `center` outwards, as a fraction of the box on each axis.
    Radial {
        shape: UiRadialGradientShape,
        center: [f32; 2],
    },
    /// A line once around `center`, as a fraction of the box on each axis,
    /// starting `from` up and running clockwise as CSS measures angles.
    Conic { from: UiAngle, center: [f32; 2] },
}

/// What two gradients must share to share a rasterized ramp.
///
/// The key is the stop list and nothing else. A gradient's geometry -- its
/// angle, its shape, where its centre sits -- and the size of the box it paints
/// into are per-instance and resolved when the instance is built, so two
/// elements of different sizes drawing the same colours share one ramp and
/// resizing an element never invalidates one.
///
/// It holds the stop list's canonical bytes rather than a digest of them. The
/// key never leaves the process, so being exact costs a few dozen bytes per
/// distinct gradient and buys the absence of collisions outright, where a
/// fixed-width digest would have meant a hashing dependency for a weaker
/// guarantee. Normalization leaves every component finite and in range, so a
/// value's bits are its identity and equal ramps always have equal keys.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GradientRampKey(Box<[u8]>);

impl GradientRampKey {
    fn of(stops: &[NormalizedStop]) -> Self {
        let mut bytes = Vec::with_capacity(stops.len() * 20);
        for stop in stops {
            for channel in stop.color {
                bytes.extend_from_slice(&channel.to_bits().to_le_bytes());
            }
            bytes.extend_from_slice(&stop.position.to_bits().to_le_bytes());
        }
        Self(bytes.into_boxed_slice())
    }
}

/// A gradient in the form paint draws from.
///
/// Its stops are ascending, span the whole colour line from `0` to `1`, and
/// number at least two. Those invariants are why the fields are private:
/// [`NormalizedGradient::normalize`] is the only way to build one, so the
/// rasterizer and the ramp cache can rely on them rather than re-check them.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedGradient {
    geometry: GradientGeometry,
    stops: Vec<NormalizedStop>,
}

impl NormalizedGradient {
    /// Where this gradient's colour line runs.
    pub fn geometry(&self) -> GradientGeometry {
        self.geometry
    }

    /// The colours along that line, ascending and spanning it.
    pub fn stops(&self) -> &[NormalizedStop] {
        &self.stops
    }

    /// What this gradient shares a rasterized ramp with.
    pub fn ramp_key(&self) -> GradientRampKey {
        GradientRampKey::of(&self.stops)
    }
}

#[cfg(test)]
#[path = "tests/gradient/mod.rs"]
mod tests;
