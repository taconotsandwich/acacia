//! A gradient in the one form paint stores and the GPU evaluates directly.
//!
//! `acacia-ui-api`'s `UiGradient` is the description of a gradient and stays
//! the only one: it is what an author writes and what crosses the ABI. It is
//! also arena-backed (`UiSliceRef<UiGradientStop>`) and states its positions in
//! units -- `em`, `rem`, `vw` -- that only a font size and a viewport can
//! resolve, so paint can neither hold one nor read one. What lives here is that
//! record's *normalized* form: the same gradient with its positions already
//! resolved to fractions, ordered and ready for upload into the GPU stop buffer.
//!
//! The vocabulary that needs no resolution is reused rather than restated. An
//! angle is a [`UiAngle`] and a radial shape is a [`UiRadialGradientShape`],
//! spelled exactly as the ABI spells them; only the values that had to be
//! resolved against something paint cannot see arrive here already resolved.

use std::f32::consts::{PI, TAU};

use acacia_ui_api::{UiAngle, UiRadialGradientShape};

use crate::color::srgb_to_linear;

mod line;
mod normalize;

pub use line::GradientLine;

/// Which color space gradient stop interpolation runs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum GradientColorSpace {
    #[default]
    Srgb = 0,
    SrgbLinear = 1,
    Oklab = 2,
    Oklch = 3,
}

impl GradientColorSpace {
    pub const fn shader_code(self) -> u32 {
        self as u32
    }
}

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
    /// Un-premultiplied authored sRGB RGBA, channels in `0..=1`.
    pub color: [f32; 4],
    /// Where the stop sits on the colour line, or `None` when the author left
    /// it to be distributed.
    pub position: Option<f32>,
}

/// One stop of a [`NormalizedGradient`]: always placed, never out of order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedStop {
    /// Un-premultiplied authored sRGB RGBA, every channel in `0..=1`.
    pub color: [f32; 4],
    /// Position along the colour line.
    pub position: f32,
}

/// Where a gradient's colour line runs inside the box it paints.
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

impl GradientGeometry {
    pub fn shader_kind(self) -> u32 {
        match self {
            Self::Linear { .. } => crate::instance::UI_GRADIENT_LINEAR,
            Self::Radial { .. } => crate::instance::UI_GRADIENT_RADIAL,
            Self::Conic { .. } => crate::instance::UI_GRADIENT_CONIC,
        }
    }
}

/// A gradient in the form paint draws from.
///
/// Its stops are ascending and number at least two. Those invariants are why
/// the fields are private: [`NormalizedGradient::normalize`] and
/// [`NormalizedGradient::normalize_with`] are the only ways to build one.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedGradient {
    geometry: GradientGeometry,
    stops: Vec<NormalizedStop>,
    repeating: bool,
    color_space: GradientColorSpace,
}

/// An analytic gradient evaluated across `size` as a layer mask.
#[derive(Clone, Debug, PartialEq)]
pub struct UIGradientMask {
    pub gradient: NormalizedGradient,
    pub size: [f32; 2],
}

impl UIGradientMask {
    pub fn new(gradient: NormalizedGradient, size: [f32; 2]) -> Option<Self> {
        if size[0].is_finite() && size[1].is_finite() && size[0] > 0.0 && size[1] > 0.0 {
            Some(Self { gradient, size })
        } else {
            None
        }
    }
}

impl NormalizedGradient {
    /// Where this gradient's colour line runs.
    pub fn geometry(&self) -> GradientGeometry {
        self.geometry
    }

    /// The colours along that line, ascending.
    pub fn stops(&self) -> &[NormalizedStop] {
        &self.stops
    }

    /// Whether positions repeat periodically across `[first_stop..last_stop]`.
    pub fn is_repeating(&self) -> bool {
        self.repeating
    }

    /// The color space in which adjacent stops are interpolated.
    pub fn color_space(&self) -> GradientColorSpace {
        self.color_space
    }

    /// Canonical key of this stop sequence + interpolation settings for storage dedup.
    pub fn stops_key(&self) -> Box<[u8]> {
        let mut bytes = Vec::with_capacity(self.stops.len() * 20);
        for stop in &self.stops {
            for channel in stop.color {
                bytes.extend_from_slice(&channel.to_bits().to_le_bytes());
            }
            bytes.extend_from_slice(&stop.position.to_bits().to_le_bytes());
        }
        bytes.into_boxed_slice()
    }

    /// Evaluate the normalized gradient analytically at point `point` in a box of `size`.
    /// Returns straight authored sRGB RGBA (`[0..=1]`).
    pub fn evaluate_at(&self, size: [f32; 2], point: [f32; 2]) -> [f32; 4] {
        let line = self.geometry.line(size);
        let rel = [point[0] - line.origin[0], point[1] - line.origin[1]];
        let along = match self.geometry {
            GradientGeometry::Conic { .. } => {
                let across = line.extent[0] * rel[1] - line.extent[1] * rel[0];
                let proj = line.extent[0] * rel[0] + line.extent[1] * rel[1];
                if across.abs() < 1e-6 && proj.abs() < 1e-6 {
                    0.0
                } else {
                    (across.atan2(proj) / TAU).rem_euclid(1.0)
                }
            }
            GradientGeometry::Linear { .. } => {
                let denom = line.extent[0] * line.extent[0] + line.extent[1] * line.extent[1];
                if denom <= 0.0 {
                    1.0
                } else {
                    (rel[0] * line.extent[0] + rel[1] * line.extent[1]) / denom
                }
            }
            GradientGeometry::Radial { .. } => {
                if line.extent[0] <= 0.0 || line.extent[1] <= 0.0 {
                    1.0
                } else {
                    (rel[0] / line.extent[0]).hypot(rel[1] / line.extent[1])
                }
            }
        };
        self.evaluate(along)
    }

    /// Evaluate the normalized stops analytically at color-line position `along`.
    /// Returns straight authored sRGB RGBA (`[0..=1]`).
    pub fn evaluate(&self, along: f32) -> [f32; 4] {
        let Some(first) = self.stops.first() else {
            return [0.0; 4];
        };
        let Some(last) = self.stops.last() else {
            return first.color;
        };
        let t = if self.repeating {
            let period = last.position - first.position;
            if period <= 1e-6 {
                return last.color;
            }
            first.position + ((along - first.position) / period).rem_euclid(1.0) * period
        } else {
            along.clamp(first.position, last.position)
        };
        if t < first.position {
            return first.color;
        }
        if t >= last.position {
            return last.color;
        }
        for pair in self.stops.windows(2) {
            let s0 = pair[0];
            let s1 = pair[1];
            if t < s1.position && s1.position > s0.position {
                let u = (t - s0.position) / (s1.position - s0.position);
                return interpolate_srgb(s0.color, s1.color, u, self.color_space);
            }
        }
        last.color
    }
}

fn interpolate_srgb(c0: [f32; 4], c1: [f32; 4], u: f32, space: GradientColorSpace) -> [f32; 4] {
    let a = c0[3] + (c1[3] - c0[3]) * u;
    match space {
        GradientColorSpace::Srgb => {
            if a <= 1e-5 {
                return [0.0, 0.0, 0.0, a];
            }
            let r = (c0[0] * c0[3] + (c1[0] * c1[3] - c0[0] * c0[3]) * u) / a;
            let g = (c0[1] * c0[3] + (c1[1] * c1[3] - c0[1] * c0[3]) * u) / a;
            let b = (c0[2] * c0[3] + (c1[2] * c1[3] - c0[2] * c0[3]) * u) / a;
            [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), a]
        }
        GradientColorSpace::SrgbLinear => {
            if a <= 1e-5 {
                return [0.0, 0.0, 0.0, a];
            }
            let l0 = srgb_to_linear(c0);
            let l1 = srgb_to_linear(c1);
            let linear = [
                ((l0[0] * c0[3] + (l1[0] * c1[3] - l0[0] * c0[3]) * u) / a).clamp(0.0, 1.0),
                ((l0[1] * c0[3] + (l1[1] * c1[3] - l0[1] * c0[3]) * u) / a).clamp(0.0, 1.0),
                ((l0[2] * c0[3] + (l1[2] * c1[3] - l0[2] * c0[3]) * u) / a).clamp(0.0, 1.0),
                a,
            ];
            crate::color::linear_to_srgb(linear)
        }
        GradientColorSpace::Oklab | GradientColorSpace::Oklch => {
            if a <= 1e-5 {
                return [0.0, 0.0, 0.0, a];
            }
            let lab0 = linear_srgb_to_oklab(srgb_to_linear(c0));
            let lab1 = linear_srgb_to_oklab(srgb_to_linear(c1));
            let lab = if space == GradientColorSpace::Oklab {
                [
                    (lab0[0] * c0[3] + (lab1[0] * c1[3] - lab0[0] * c0[3]) * u) / a,
                    (lab0[1] * c0[3] + (lab1[1] * c1[3] - lab0[1] * c0[3]) * u) / a,
                    (lab0[2] * c0[3] + (lab1[2] * c1[3] - lab0[2] * c0[3]) * u) / a,
                ]
            } else {
                let ch0 = lab0[1].hypot(lab0[2]);
                let ch1 = lab1[1].hypot(lab1[2]);
                let achr0 = ch0 < 1e-4;
                let achr1 = ch1 < 1e-4;
                let mut h0 = if achr0 { 0.0 } else { lab0[2].atan2(lab0[1]) };
                let mut h1 = if achr1 { 0.0 } else { lab1[2].atan2(lab1[1]) };
                if achr0 && !achr1 {
                    h0 = h1;
                } else if achr1 && !achr0 {
                    h1 = h0;
                }
                let mut dh = h1 - h0;
                if dh > PI {
                    dh -= TAU;
                } else if dh < -PI {
                    dh += TAU;
                }
                let h = if achr0 && achr1 { 0.0 } else { h0 + dh * u };
                let l = (lab0[0] * c0[3] + (lab1[0] * c1[3] - lab0[0] * c0[3]) * u) / a;
                let ch = (ch0 * c0[3] + (ch1 * c1[3] - ch0 * c0[3]) * u) / a;
                [l, ch * h.cos(), ch * h.sin()]
            };
            let rgb = oklab_to_linear_srgb(lab);
            crate::color::linear_to_srgb([
                rgb[0].clamp(0.0, 1.0),
                rgb[1].clamp(0.0, 1.0),
                rgb[2].clamp(0.0, 1.0),
                a,
            ])
        }
    }
}

fn linear_srgb_to_oklab(c: [f32; 4]) -> [f32; 3] {
    let l = 0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_99 * c[2];
    let m = 0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2];
    let s = 0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2];
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    [
        0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    ]
}

fn oklab_to_linear_srgb(lab: [f32; 3]) -> [f32; 3] {
    let l_ = lab[0] + 0.396_337_77 * lab[1] + 0.215_803_76 * lab[2];
    let m_ = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s_ = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

#[cfg(test)]
#[path = "tests/gradient/mod.rs"]
mod tests;
