//! A gradient rasterized on its own, so it can be read as an image.
//!
//! A background gradient never needs this: its quad samples the shared ramp and
//! the shader places the colour line. A mask is read differently -- the
//! compositor samples it as a texture stretched over a layer -- so a gradient
//! used as one has to exist as pixels first. Those pixels are worked out here,
//! on the CPU, by the very reading the shader makes: the same position along
//! the line, and the same interpolation between the ramp's texels. A gradient
//! therefore looks the same whether it paints a box or masks one.
//!
//! The image is keyed by everything its pixels depend on -- the stops, the
//! geometry and the size -- held as exact bytes, as a ramp key is. Two elements
//! masked by one gradient at one size share one texture, and a gradient whose
//! angle moves is a new image rather than an old one rewritten.

use std::f32::consts::TAU;
use std::hash::{Hash, Hasher};

use acacia_ui_api::UiRadialGradientShape;

use super::ramp::sample;
use super::{GradientGeometry, NormalizedGradient, RAMP_WIDTH};

/// A gradient painted into a box of one size, as an image source.
///
/// One texel stands for one pixel of the box, up to
/// [`UiGradientImage::MAX_DIMENSION`] on either axis; a larger box is drawn at
/// that resolution and stretched, which a mask -- already stretched over its
/// layer -- reads as a slightly softer edge rather than a missing one.
#[derive(Clone, Debug)]
pub struct UiGradientImage {
    gradient: NormalizedGradient,
    extent: [f32; 2],
    size: [u32; 2],
    key: Box<[u8]>,
}

impl UiGradientImage {
    /// The most texels an image is drawn at along either axis.
    pub const MAX_DIMENSION: u32 = 2048;

    /// `gradient` painted into a box of `extent` pixels, or `None` when the box
    /// covers no pixels at all.
    pub fn new(gradient: NormalizedGradient, extent: [f32; 2]) -> Option<Self> {
        if !extent.iter().all(|axis| axis.is_finite() && *axis > 0.0) {
            return None;
        }
        let size = extent.map(|axis| (axis.ceil() as u32).clamp(1, Self::MAX_DIMENSION));
        let key = image_key(&gradient, extent, size);
        Some(Self {
            gradient,
            extent,
            size,
            key,
        })
    }

    /// The gradient this image draws.
    pub fn gradient(&self) -> &NormalizedGradient {
        &self.gradient
    }

    /// Texels across and down.
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// The image as `size` RGBA8 texels, row-major, with sRGB-encoded RGB and
    /// linear alpha exactly as the ramp store holds them.
    pub fn rasterize(&self) -> Vec<u8> {
        let ramp: Vec<[f32; 4]> = (0..RAMP_WIDTH)
            .map(|texel| {
                sample(
                    self.gradient.stops(),
                    (texel as f32 + 0.5) / RAMP_WIDTH as f32,
                )
            })
            .collect();
        let geometry = self.gradient.geometry();
        let line = geometry.line(self.extent);
        let [width, height] = self.size;
        let scale = [
            self.extent[0] / width as f32,
            self.extent[1] / height as f32,
        ];
        let mut texels = Vec::with_capacity(width as usize * height as usize * 4);
        for row in 0..height {
            for column in 0..width {
                let point = [
                    (column as f32 + 0.5) * scale[0] - line.origin[0],
                    (row as f32 + 0.5) * scale[1] - line.origin[1],
                ];
                let along = position_along_line(geometry, point, line.extent).clamp(0.0, 1.0);
                let color = crate::color::linear_to_srgb(read_ramp(&ramp, along));
                texels.extend(color.map(|channel| (channel * 255.0 + 0.5) as u8));
            }
        }
        texels
    }
}

impl PartialEq for UiGradientImage {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for UiGradientImage {}

impl Hash for UiGradientImage {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// How far along its colour line `relative` -- a point measured from the
/// line's origin -- lies, before clamping. The shader's reading, line for line.
fn position_along_line(geometry: GradientGeometry, relative: [f32; 2], extent: [f32; 2]) -> f32 {
    match geometry {
        GradientGeometry::Linear { .. } => {
            let denominator = extent[0] * extent[0] + extent[1] * extent[1];
            if denominator <= 0.0 {
                return 1.0;
            }
            (relative[0] * extent[0] + relative[1] * extent[1]) / denominator
        }
        GradientGeometry::Radial { .. } => {
            if extent[0] <= 0.0 || extent[1] <= 0.0 {
                return 1.0;
            }
            (relative[0] / extent[0]).hypot(relative[1] / extent[1])
        }
        GradientGeometry::Conic { .. } => {
            let across = extent[0] * relative[1] - extent[1] * relative[0];
            let along = extent[0] * relative[0] + extent[1] * relative[1];
            (across.atan2(along) / TAU).rem_euclid(1.0)
        }
    }
}

/// The ramp read at `along` as a filtering sampler reads it: half a texel in
/// from each end, and linear between the two texels either side.
fn read_ramp(ramp: &[[f32; 4]], along: f32) -> [f32; 4] {
    let last = ramp.len().saturating_sub(1);
    let at = along * last as f32;
    let before = (at.floor() as usize).min(last);
    let after = (before + 1).min(last);
    let fraction = at - before as f32;
    let mut color = [0.0; 4];
    for (channel, value) in color.iter_mut().enumerate() {
        *value = ramp[before][channel] + (ramp[after][channel] - ramp[before][channel]) * fraction;
    }
    color
}

/// Every input of an image's pixels, as exact bytes.
fn image_key(gradient: &NormalizedGradient, extent: [f32; 2], size: [u32; 2]) -> Box<[u8]> {
    let mut bytes = Vec::new();
    let mut floats = |values: &[f32]| {
        for value in values {
            bytes.extend_from_slice(&value.to_bits().to_le_bytes());
        }
    };
    match gradient.geometry() {
        GradientGeometry::Linear { angle } => floats(&[0.0, angle.radians]),
        GradientGeometry::Radial { shape, center } => {
            let shape = match shape {
                UiRadialGradientShape::Circle => 0.0,
                UiRadialGradientShape::Ellipse => 1.0,
            };
            floats(&[1.0, shape, center[0], center[1]]);
        }
        GradientGeometry::Conic { from, center } => {
            floats(&[2.0, from.radians, center[0], center[1]]);
        }
    }
    floats(&extent);
    for stop in gradient.stops() {
        floats(&stop.color);
        floats(&[stop.position]);
    }
    for axis in size {
        bytes.extend_from_slice(&axis.to_le_bytes());
    }
    bytes.into_boxed_slice()
}
