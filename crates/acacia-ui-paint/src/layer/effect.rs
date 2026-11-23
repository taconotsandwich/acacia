//! A layer's effect chain, and the passes that run it.
//!
//! An isolated subtree is put through an ordered list of effects, each reading
//! what the one before it wrote. A filter, a mask and a backdrop are all steps
//! of that one list rather than layers of their own, so a box that asks for
//! several of them is isolated once and its steps run in the order CSS states.
//!
//! A step is a value rather than a property it was authored with, so whatever
//! wants a blurred, tinted copy beneath a subtree asks for [`UiEffect::DropShadow`]
//! whether the author spelled it as a filter or otherwise.
//!
//! A blend ends the chain: it is how the composite lays the result down rather
//! than a pass over it.

use crate::instance::{UiBlurAxis, UiImageSource};
use crate::layer::UiMaskMode;

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
pub type UiColorTransform = [[f32; 4]; 3];
pub const COLOR_IDENTITY: UiColorTransform = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

/// Names one kind of [`UiEffect`].
///
/// The numbers are permanent. An effect keeps its id for as long as it exists,
/// a retired effect leaves its id unused, and a new effect takes the next free
/// number, so whatever names an effect by id never comes to name another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UiEffectId(u16);

impl UiEffectId {
    pub const BLUR: Self = Self(0);
    pub const COLOR_MATRIX: Self = Self(1);
    pub const MASK: Self = Self(2);
    pub const BACKDROP: Self = Self(3);
    /// Reserved for an effect that runs an authored shader. No [`UiEffect`]
    /// carries it yet.
    pub const SHADER: Self = Self(4);
    pub const DROP_SHADOW: Self = Self(5);
    pub const BLEND: Self = Self(6);

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// A colour transform followed by an alpha multiplier: every filter function
/// that reads only the pixel it is at.
///
/// The transform is stated about straight colour, so it is applied with the
/// coverage taken out and the result is clamped before anything reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiColorMatrix {
    pub color: UiColorTransform,
    pub alpha: f32,
}

impl UiColorMatrix {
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

    fn of(color: UiColorTransform) -> Self {
        Self {
            color,
            ..Self::IDENTITY
        }
    }
}

/// How a layer's result is laid onto what lies behind it: the blend modes of
/// the compositing specification, in its order, and `plus-lighter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiBlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    PlusLighter,
}

impl UiBlendMode {
    /// Whether the composite reads a copy of what lies behind the layer.
    ///
    /// Five modes are one blend state each, which the GPU computes against
    /// the target as it writes; every other mode needs the backdrop's colour
    /// in the shader, so the backdrop is drawn into a surface of its own.
    pub fn reads_backdrop(self) -> bool {
        !matches!(
            self,
            Self::Normal
                | Self::Multiply
                | Self::Screen
                | Self::Darken
                | Self::Lighten
                | Self::PlusLighter
        )
    }

    /// The number the composite shader knows this mode by: its place in the
    /// list above.
    pub fn shader_code(self) -> f32 {
        f32::from(self as u8)
    }
}

/// One step of a layer's effect chain.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEffect {
    /// Gaussian blur of this standard deviation, in layer pixels.
    Blur(f32),
    /// Transform the colour, then scale the alpha.
    ColorMatrix(UiColorMatrix),
    /// Scale the alpha by a mask image, read over the layer's own bounds so
    /// the mask covers the subtree rather than any one box of it.
    Mask {
        source: UiImageSource,
        mode: UiMaskMode,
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
    Blend(UiBlendMode),
}

impl UiEffect {
    pub fn id(&self) -> UiEffectId {
        match self {
            Self::Blur(_) => UiEffectId::BLUR,
            Self::ColorMatrix(_) => UiEffectId::COLOR_MATRIX,
            Self::Mask { .. } => UiEffectId::MASK,
            Self::Backdrop => UiEffectId::BACKDROP,
            Self::DropShadow { .. } => UiEffectId::DROP_SHADOW,
            Self::Blend(_) => UiEffectId::BLEND,
        }
    }

    /// The image this step samples, or `None` when it samples none.
    ///
    /// Everything that resolves images for a frame reads this, so a mask is
    /// asked of the asset server and measured on the GPU by the very code that
    /// answers for a background image, and a dynamic source used as a mask
    /// needs nothing of its own.
    pub fn image_source(&self) -> Option<&UiImageSource> {
        match self {
            Self::Mask { source, .. } => Some(source),
            Self::Blur(_)
            | Self::ColorMatrix(_)
            | Self::Backdrop
            | Self::DropShadow { .. }
            | Self::Blend(_) => None,
        }
    }
}

/// One operation performed while sampling a surface.
#[derive(Debug, Clone, PartialEq)]
pub struct UiLayerComposite {
    pub color: UiColorTransform,
    pub alpha: f32,
    pub mask: Option<(UiImageSource, UiMaskMode)>,
    pub blend: UiBlendMode,
}

impl Default for UiLayerComposite {
    fn default() -> Self {
        Self {
            color: COLOR_IDENTITY,
            alpha: 1.0,
            mask: None,
            blend: UiBlendMode::Normal,
        }
    }
}

impl UiLayerComposite {
    pub fn mask_mode(&self) -> f32 {
        match self.mask {
            None => 0.0,
            Some((_, UiMaskMode::Alpha)) => 1.0,
            Some((_, UiMaskMode::Luminance)) => 2.0,
        }
    }
}

/// One pass over a layer's surface, reading what the pass before it wrote.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEffectPass {
    Color(UiLayerComposite),
    Blur {
        axis: UiBlurAxis,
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
}

impl UiEffectPass {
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
    pub fn ordered(chain: &[UiEffect]) -> (Vec<Self>, UiLayerComposite) {
        let mut passes = Vec::new();
        let mut blend = UiBlendMode::Normal;
        for effect in chain {
            match effect {
                UiEffect::Blur(sigma) => blur(&mut passes, *sigma),
                UiEffect::DropShadow {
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
                UiEffect::ColorMatrix(matrix) => passes.push(Self::Color(UiLayerComposite {
                    color: matrix.color,
                    alpha: matrix.alpha.clamp(0.0, 1.0),
                    ..UiLayerComposite::default()
                })),
                UiEffect::Mask { source, mode } => passes.push(Self::Color(UiLayerComposite {
                    mask: Some((source.clone(), *mode)),
                    ..UiLayerComposite::default()
                })),
                UiEffect::Blend(mode) => blend = *mode,
                UiEffect::Backdrop => {}
            }
        }
        let folds = |pass: &mut Self| matches!(pass, Self::Color(step) if step.mask.is_none() || !blend.reads_backdrop());
        let mut composite = match passes.pop_if(folds) {
            Some(Self::Color(composite)) => composite,
            _ => UiLayerComposite::default(),
        };
        composite.blend = blend;
        (passes, composite)
    }
}

/// The two passes of a Gaussian of deviation `sigma`, or none for a blur of
/// nothing.
fn blur(passes: &mut Vec<UiEffectPass>, sigma: f32) {
    if sigma.is_finite() && sigma > 0.0 {
        for axis in [UiBlurAxis::Across, UiBlurAxis::Down] {
            passes.push(UiEffectPass::Blur { axis, sigma });
        }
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
