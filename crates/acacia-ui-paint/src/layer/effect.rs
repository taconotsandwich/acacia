//! Ordered filter passes. Each operation reads the clamped result of its predecessor.

use crate::instance::{UiBlurAxis, UiImageSource};
use crate::layer::{UiFilterOp, UiLayerEffect, UiMaskMode};

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
pub type UiColorTransform = [[f32; 4]; 3];
pub const COLOR_IDENTITY: UiColorTransform = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

/// One operation performed while sampling a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayerComposite {
    pub color: UiColorTransform,
    pub alpha: f32,
    pub mask: Option<(UiImageSource, UiMaskMode)>,
}

impl Default for UiLayerComposite {
    fn default() -> Self {
        Self {
            color: COLOR_IDENTITY,
            alpha: 1.0,
            mask: None,
        }
    }
}

impl UiLayerComposite {
    /// The final composite; filters have already run in their own ordered passes.
    pub fn of(effect: &UiLayerEffect) -> Self {
        match effect {
            UiLayerEffect::Mask { source, mode } => Self {
                mask: Some((source.clone(), *mode)),
                ..Self::default()
            },
            UiLayerEffect::Backdrop { opacity, .. } => Self {
                alpha: opacity.clamp(0.0, 1.0),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    pub fn mask_mode(&self) -> f32 {
        match self.mask {
            None => 0.0,
            Some((_, UiMaskMode::Alpha)) => 1.0,
            Some((_, UiMaskMode::Luminance)) => 2.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiFilterPass {
    Color(UiLayerComposite),
    Blur { axis: UiBlurAxis, sigma: f32 },
}

impl UiFilterPass {
    pub fn ordered(ops: &[UiFilterOp]) -> Vec<Self> {
        let mut passes = Vec::new();
        for op in ops {
            let mut color = UiLayerComposite::default();
            match *op {
                UiFilterOp::Blur(sigma) => {
                    if sigma.is_finite() && sigma > 0.0 {
                        passes.push(Self::Blur {
                            axis: UiBlurAxis::Across,
                            sigma,
                        });
                        passes.push(Self::Blur {
                            axis: UiBlurAxis::Down,
                            sigma,
                        });
                    }
                    continue;
                }
                UiFilterOp::Brightness(amount) => color.color = scale(amount.max(0.0), 0.0),
                UiFilterOp::Contrast(amount) => {
                    let amount = amount.max(0.0);
                    color.color = scale(amount, 0.5 * (1.0 - amount));
                }
                UiFilterOp::Grayscale(amount) => {
                    color.color = saturate(1.0 - amount.clamp(0.0, 1.0))
                }
                UiFilterOp::Opacity(amount) => color.alpha = amount.clamp(0.0, 1.0),
                UiFilterOp::Saturate(amount) => color.color = saturate(amount.max(0.0)),
            }
            passes.push(Self::Color(color));
        }
        passes
    }
}

fn scale(factor: f32, offset: f32) -> UiColorTransform {
    let mut out = [[0.0; 4]; 3];
    for (channel, row) in out.iter_mut().enumerate() {
        row[channel] = factor;
        row[3] = offset;
    }
    out
}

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

#[cfg(test)]
#[path = "../tests/layer/effect/mod.rs"]
mod tests;
