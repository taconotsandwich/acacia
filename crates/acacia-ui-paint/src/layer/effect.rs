//! A layer's effect chain, and the passes that run it.
//!
//! An isolated subtree is put through an ordered list of effects, each reading
//! what the one before it wrote. A filter, a mask and a backdrop are all steps
//! of that one list rather than layers of their own, so a box that asks for
//! several of them is isolated once and its steps run in the order CSS states.
//!
//! A step is a value rather than a property it was authored with, so whatever
//! wants a blurred, tinted copy beneath a subtree asks for [`UIEffect::DropShadow`]
//! whether the author spelled it as a filter or otherwise.
//!
//! A blend ends the chain: it is how the composite lays the result down rather
//! than a pass over it.

use acacia_ui_api::UIBlendMode;

use crate::instance::{UIBlurAxis, UIImageSource};
use crate::layer::UIMaskMode;

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
pub type UIColorTransform = [[f32; 4]; 3];
pub const COLOR_IDENTITY: UIColorTransform = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// Names one kind of [`UIEffect`].
///
/// The numbers are permanent. An effect keeps its id for as long as it exists,
/// a retired effect leaves its id unused, and a new effect takes the next free
/// number, so whatever names an effect by id never comes to name another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UIEffectId(u16);

impl UIEffectId {
    pub const BLUR: Self = Self(0);
    pub const COLOR_MATRIX: Self = Self(1);
    pub const MASK: Self = Self(2);
    pub const BACKDROP: Self = Self(3);
    /// Runs an authored UI material shader pass over the isolated layer.
    pub const SHADER: Self = Self(4);
    pub const DROP_SHADOW: Self = Self(5);
    pub const BLEND: Self = Self(6);

    pub const fn value(self) -> u16 {
        self.0
    }
}

/// A colour transform followed by an alpha multiplier: every filter function
/// that reads only the pixel it is at.
///
/// The transform is stated about straight colour, so it is applied with the
/// coverage taken out and the result is clamped before anything reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UIColorMatrix {
    pub color: UIColorTransform,
    pub alpha: f32,
}

impl UIColorMatrix {
    pub const IDENTITY: Self = Self {
        color: COLOR_IDENTITY,
        alpha: 1.0,
    };

    /// Scale the colour by `amount`.
    pub fn brightness(amount: f32) -> Self {
        Self::of(scale(amount.max(0.0), 0.0))
    }

    /// Push the colour away from mid grey by `amount`.
    pub fn contrast(amount: f32) -> Self {
        let amount = amount.max(0.0);
        Self::of(scale(amount, 0.5 * (1.0 - amount)))
    }

    /// Drain `amount` of the colour, 1 leaving pure luminance.
    pub fn grayscale(amount: f32) -> Self {
        Self::of(saturate(1.0 - amount.clamp(0.0, 1.0)))
    }

    /// Scale the alpha by `amount`.
    pub fn opacity(amount: f32) -> Self {
        Self {
            alpha: amount.clamp(0.0, 1.0),
            ..Self::IDENTITY
        }
    }

    /// Scale the distance from luminance by `amount`.
    pub fn saturate(amount: f32) -> Self {
        Self::of(saturate(amount.max(0.0)))
    }

    /// Shift hues toward warm sepia tones by `amount` (`0..=1`).
    pub fn sepia(amount: f32) -> Self {
        let t = 1.0 - amount.clamp(0.0, 1.0);
        Self::of([
            [0.393 + 0.607 * t, 0.769 - 0.769 * t, 0.189 - 0.189 * t, 0.0],
            [0.349 - 0.349 * t, 0.686 + 0.314 * t, 0.168 - 0.168 * t, 0.0],
            [0.272 - 0.272 * t, 0.534 - 0.534 * t, 0.131 + 0.869 * t, 0.0],
        ])
    }

    /// Invert colours by `amount` (`0..=1`), matching CSS `invert()`.
    pub fn invert(amount: f32) -> Self {
        let a = amount.clamp(0.0, 1.0);
        Self::of(scale(1.0 - 2.0 * a, a))
    }

    /// Rotate colours around the CSS `hue-rotate(radians)` matrix.
    pub fn hue_rotate(radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::of([
            [
                0.213 + cos * 0.787 - sin * 0.213,
                0.715 - cos * 0.715 - sin * 0.715,
                0.072 - cos * 0.072 + sin * 0.928,
                0.0,
            ],
            [
                0.213 - cos * 0.213 + sin * 0.143,
                0.715 + cos * 0.285 + sin * 0.140,
                0.072 - cos * 0.072 - sin * 0.283,
                0.0,
            ],
            [
                0.213 - cos * 0.213 - sin * 0.787,
                0.715 - cos * 0.715 + sin * 0.715,
                0.072 + cos * 0.928 + sin * 0.072,
                0.0,
            ],
        ])
    }

    fn of(color: UIColorTransform) -> Self {
        Self {
            color,
            ..Self::IDENTITY
        }
    }
}

/// Identifies an authored custom UI material (`MaterialInstance` or `MaterialShader`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UIMaterialRef {
    Key(String),
    Asset(acacia_core::AssetId),
}

/// Where a CSS `mask-image` is positioned and clipped relative to a layer's
/// canvas bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct UIMaskPlacement {
    /// Mask positioning box (`mask-origin`) in element-local coordinates.
    pub local_origin: [f32; 4],
    /// Mask painting clip box (`mask-clip`) in element-local coordinates, or
    /// `None` for `no-clip`.
    pub local_clip: Option<[f32; 4]>,
    /// Matrix projecting canvas coordinates back into element-local space.
    pub canvas_to_local: [f32; 16],
    /// `mask-size`, `mask-position`, and `mask-repeat` resolved with background
    /// layout semantics.
    pub layout: crate::instance::UIBackgroundImageLayout,
}

/// Custom UI material pass specification carried by [`UIEffect::Shader`].
#[derive(Debug, Clone, PartialEq)]
pub struct UIShaderEffect {
    pub material: UIMaterialRef,
    pub element_rect: [f32; 4],
    pub opacity: f32,
    pub properties: Vec<(String, acacia_value::Value)>,
}

/// What source supplies coverage or luminance for a layer mask.
#[derive(Debug, Clone, PartialEq)]
pub enum UIMaskSource {
    Image(UIImageSource),
    Gradient(crate::gradient::UIGradientMask),
}

/// One step of a layer's effect chain.
#[derive(Debug, Clone, PartialEq)]
pub enum UIEffect {
    /// Gaussian blur of this standard deviation, in layer pixels.
    Blur(f32),
    /// Transform the colour, then scale the alpha.
    ColorMatrix(UIColorMatrix),
    /// Scale the alpha by a mask image or analytic gradient, read over the
    /// layer's mask bounds so the mask covers the subtree rather than any one box.
    Mask {
        source: UIMaskSource,
        mode: UIMaskMode,
    },
    /// Start from the parent's paint preceding this layer rather than from
    /// the layer's own batches: what a backdrop filter reads. It is where the
    /// chain starts, so it means something only as the first step.
    Backdrop,
    /// Draw the coverage so far, blurred by `deviation` layer pixels, moved by
    /// `offset` and painted in `color`, beneath what the chain had drawn.
    /// `color` is straight linear RGBA.
    DropShadow {
        offset: [f32; 2],
        deviation: f32,
        color: [f32; 4],
    },
    /// Lay what the chain produced onto what lies behind the layer in this
    /// mode. The composite does it, so it is the chain's last word wherever
    /// it is listed.
    /// Runs an authored UI material shader over the layer's coverage surface.
    Shader(UIShaderEffect),
    Blend(UIBlendMode),
}

impl UIEffect {
    pub fn id(&self) -> UIEffectId {
        match self {
            Self::Blur(_) => UIEffectId::BLUR,
            Self::ColorMatrix(_) => UIEffectId::COLOR_MATRIX,
            Self::Mask { .. } => UIEffectId::MASK,
            Self::Backdrop => UIEffectId::BACKDROP,
            Self::DropShadow { .. } => UIEffectId::DROP_SHADOW,
            Self::Shader(_) => UIEffectId::SHADER,
            Self::Blend(_) => UIEffectId::BLEND,
        }
    }

    /// The image this step samples, or `None` when it samples none.
    ///
    /// Everything that resolves images for a frame reads this, so a texture mask
    /// is asked of the asset server and measured on the GPU by the very code
    /// that answers for a background image. Analytic gradient masks need no
    /// texture resolution at all.
    pub fn image_source(&self) -> Option<&UIImageSource> {
        match self {
            Self::Mask {
                source: UIMaskSource::Image(image),
                ..
            } => Some(image),
            Self::Mask {
                source: UIMaskSource::Gradient(_),
                ..
            }
            | Self::Blur(_)
            | Self::ColorMatrix(_)
            | Self::Backdrop
            | Self::DropShadow { .. }
            | Self::Shader(_)
            | Self::Blend(_) => None,
        }
    }
}

/// One operation performed while sampling a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct UILayerComposite {
    pub color: UIColorTransform,
    pub alpha: f32,
    pub mask: Option<(UIMaskSource, UIMaskMode)>,
    pub blend: UIBlendMode,
}

impl Default for UILayerComposite {
    fn default() -> Self {
        Self {
            color: COLOR_IDENTITY,
            alpha: 1.0,
            mask: None,
            blend: UIBlendMode::Normal,
        }
    }
}

impl UILayerComposite {
    pub fn mask_mode(&self) -> f32 {
        match self.mask {
            None => 0.0,
            Some((_, UIMaskMode::Alpha)) => 1.0,
            Some((_, UIMaskMode::Luminance)) => 2.0,
        }
    }
}

/// One pass over a layer's surface, reading what the pass before it wrote.
#[derive(Debug, Clone, PartialEq)]
pub enum UIEffectPass {
    Color(UILayerComposite),
    Blur {
        axis: UIBlurAxis,
        sigma: f32,
    },
    /// Paint the coverage of what the pass before it wrote, moved by `offset`
    /// layer pixels and tinted `color`, beneath stage `source`: what the chain
    /// had drawn before the blur that softened the shadow.
    Shadow {
        offset: [f32; 2],
        color: [f32; 4],
        source: usize,
    },
    Shader(UIShaderEffect),
}

impl UIEffectPass {
    /// The passes `chain` runs, in order, and the composite that places what
    /// the last of them wrote.
    ///
    /// A colour step at the end of the chain is applied by the composite
    /// rather than by a pass of its own: the composite samples the surface
    /// once whatever it does to it, so a pass that did nothing but that would
    /// be a whole surface written to be read once.
    ///
    /// A drop shadow is the blur's two passes and one more: the shadow pass
    /// reads the blurred stage for coverage and the stage before the blur for
    /// what lands on top, so the shadow needs no blur of its own.
    ///
    /// A blend that reads the backdrop is handed the backdrop where a mask
    /// would be, so a masking step stays a pass of its own beside one.
    pub fn ordered(chain: &[UIEffect]) -> (Vec<Self>, UILayerComposite) {
        let mut passes = Vec::new();
        let mut blend = UIBlendMode::Normal;
        for effect in chain {
            match effect {
                UIEffect::Blur(sigma) => blur(&mut passes, *sigma),
                UIEffect::DropShadow {
                    offset,
                    deviation,
                    color,
                } => {
                    let source = passes.len();
                    blur(&mut passes, *deviation);
                    passes.push(Self::Shadow {
                        offset: *offset,
                        color: *color,
                        source,
                    });
                }
                UIEffect::ColorMatrix(matrix) => passes.push(Self::Color(UILayerComposite {
                    color: matrix.color,
                    alpha: matrix.alpha.clamp(0.0, 1.0),
                    ..UILayerComposite::default()
                })),
                UIEffect::Mask { source, mode } => passes.push(Self::Color(UILayerComposite {
                    mask: Some((source.clone(), *mode)),
                    ..UILayerComposite::default()
                })),
                UIEffect::Shader(spec) => passes.push(Self::Shader(spec.clone())),
                UIEffect::Blend(mode) => blend = *mode,
                UIEffect::Backdrop => {}
            }
        }
        let folds =
            |pass: &mut Self| matches!(pass, Self::Color(step) if step.mask.is_none() || !blend.reads_backdrop());
        let mut composite = match passes.pop_if(folds) {
            Some(Self::Color(composite)) => composite,
            _ => UILayerComposite::default(),
        };
        composite.blend = blend;
        (passes, composite)
    }
}

/// The two passes of a Gaussian of deviation `sigma`, or none for a blur of
/// nothing.
fn blur(passes: &mut Vec<UIEffectPass>, sigma: f32) {
    if sigma.is_finite() && sigma > 0.0 {
        for axis in [UIBlurAxis::Across, UIBlurAxis::Down] {
            passes.push(UIEffectPass::Blur { axis, sigma });
        }
    }
}

fn scale(factor: f32, offset: f32) -> UIColorTransform {
    let mut out = [[0.0; 4]; 3];
    for (channel, row) in out.iter_mut().enumerate() {
        row[channel] = factor;
        row[3] = offset;
    }
    out
}

fn saturate(amount: f32) -> UIColorTransform {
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
