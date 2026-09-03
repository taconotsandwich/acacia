//! What a layer's effect becomes by the time a pass can apply it.
//!
//! [`UiLayerEffect`] is written the way an author states it: a list of named
//! operations, in order, each reading what the one before it wrote. Applying it
//! that way would mean a pass per operation over a surface that only changes
//! colour. It does not have to be applied that way, because five of the six
//! operations are affine in colour -- a matrix and an offset -- and affine maps
//! compose. Folding the list gives one matrix, one offset and one alpha
//! multiplier, which one fragment applies in the composite that was already
//! going to happen.
//!
//! The sixth is the blur, which is a convolution and cannot fold into a matrix.
//! It does commute with the rest: a normalised kernel and an affine map can be
//! applied in either order to the same result, so every blur in the list is
//! gathered into one standard deviation, applied first as a pair of separable
//! passes, and the folded colour follows it in the composite.
//!
//! Nothing here clamps between operations. The chain is one map, so a value
//! that leaves the range and comes back is not cut off on the way; only the
//! result is clamped, once, where it is written.

use crate::instance::UiImageSource;
use crate::layer::{UiFilterOp, UiLayerEffect, UiMaskMode};

/// Rec. 709 luminance, over the linear colour the surface is sampled in.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// A colour transform: three rows of `[weights, offset]`.
pub type UiColorTransform = [[f32; 4]; 3];

/// The identity transform, which leaves colour as it found it.
pub const COLOR_IDENTITY: UiColorTransform = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

/// One layer's effect, folded into what the passes that resolve it need.
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayerComposite {
    /// Applied to the layer's colour, unmultiplied, in the composite.
    pub color: UiColorTransform,
    /// Multiplied into the layer's alpha.
    pub alpha: f32,
    /// The standard deviation of the blur that precedes the composite, in
    /// layer pixels. Zero is no blur and no passes.
    pub blur: f32,
    /// The image whose coverage scales the layer's alpha, and how it is read.
    pub mask: Option<(UiImageSource, UiMaskMode)>,
}

impl Default for UiLayerComposite {
    fn default() -> Self {
        Self {
            color: COLOR_IDENTITY,
            alpha: 1.0,
            blur: 0.0,
            mask: None,
        }
    }
}

impl UiLayerComposite {
    /// Fold `effect` into the numbers a pass applies.
    pub fn of(effect: &UiLayerEffect) -> Self {
        match effect {
            UiLayerEffect::None => Self::default(),
            UiLayerEffect::Mask { source, mode } => Self {
                mask: Some((source.clone(), *mode)),
                ..Self::default()
            },
            UiLayerEffect::Filter(ops) => fold(ops),
        }
    }

    /// How the composite reads the mask: nothing, its alpha, or its brightness.
    pub fn mask_mode(&self) -> f32 {
        match self.mask {
            None => 0.0,
            Some((_, UiMaskMode::Alpha)) => 1.0,
            Some((_, UiMaskMode::Luminance)) => 2.0,
        }
    }

    /// Whether the layer's surface has to be blurred before it is composited.
    pub fn is_blurred(&self) -> bool {
        self.blur > 0.0
    }
}

/// Fold a filter chain into one colour transform, one alpha multiplier and one
/// standard deviation.
///
/// Blurs add in quadrature: two Gaussians applied one after the other are one
/// Gaussian of the root of the summed variances, which is the same picture in
/// one pair of passes rather than two.
fn fold(ops: &[UiFilterOp]) -> UiLayerComposite {
    let mut color = COLOR_IDENTITY;
    let mut alpha = 1.0;
    let mut variance = 0.0;
    for op in ops {
        match *op {
            UiFilterOp::Blur(sigma) => {
                if sigma > 0.0 {
                    variance += sigma * sigma;
                }
            }
            UiFilterOp::Brightness(amount) => {
                color = after(scale(amount.max(0.0), 0.0), color);
            }
            UiFilterOp::Contrast(amount) => {
                let amount = amount.max(0.0);
                color = after(scale(amount, 0.5 * (1.0 - amount)), color);
            }
            // Draining the colour and turning the saturation down are the same
            // operation stated from the two ends of it.
            UiFilterOp::Grayscale(amount) => {
                color = after(saturate(1.0 - amount.clamp(0.0, 1.0)), color);
            }
            UiFilterOp::Opacity(amount) => alpha *= amount.clamp(0.0, 1.0),
            UiFilterOp::Saturate(amount) => color = after(saturate(amount.max(0.0)), color),
        }
    }
    UiLayerComposite {
        color,
        alpha,
        blur: variance.sqrt(),
        mask: None,
    }
}

/// The transform that scales every channel by `factor` and then adds `offset`.
fn scale(factor: f32, offset: f32) -> UiColorTransform {
    let mut out = [[0.0; 4]; 3];
    for (channel, row) in out.iter_mut().enumerate() {
        row[channel] = factor;
        row[3] = offset;
    }
    out
}

/// The transform that keeps `amount` of the distance from luminance: zero
/// leaves grey behind, one leaves the colour alone, and more exaggerates it.
fn saturate(amount: f32) -> UiColorTransform {
    let mut out = [[0.0; 4]; 3];
    for (channel, row) in out.iter_mut().enumerate() {
        for (component, weight) in LUMA.iter().enumerate() {
            let identity = if channel == component { 1.0 } else { 0.0 };
            row[component] = weight + amount * (identity - weight);
        }
    }
    out
}

/// `outer` applied to what `inner` produced, as one transform.
fn after(outer: UiColorTransform, inner: UiColorTransform) -> UiColorTransform {
    let mut out = [[0.0; 4]; 3];
    for (row, values) in out.iter_mut().enumerate() {
        for (column, value) in values.iter_mut().enumerate().take(3) {
            *value = (0..3).map(|k| outer[row][k] * inner[k][column]).sum();
        }
        values[3] = (0..3).map(|k| outer[row][k] * inner[k][3]).sum::<f32>() + outer[row][3];
    }
    out
}

#[cfg(test)]
#[path = "../tests/layer/effect/mod.rs"]
mod tests;
