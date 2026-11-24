use crate::{TweenError, TweenType, TweenValue, TweenValueKind};

/// Linear RGBA in [0, 1], matching the managed Mathematics.Color value.
/// Use Vec4 for unrestricted RGBA, including HDR material parameters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(transparent)]
pub struct TweenColor([f32; 4]);

impl TweenColor {
    pub const CLEAR: Self = Self([0.; 4]);
    pub const BLACK: Self = Self([0., 0., 0., 1.]);
    pub const WHITE: Self = Self([1.; 4]);

    pub fn new(r: f32, g: f32, b: f32, a: f32) -> Result<Self, TweenError> {
        Self::from_array([r, g, b, a])
    }
    pub fn from_array(rgba: [f32; 4]) -> Result<Self, TweenError> {
        if rgba.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)) {
            Ok(Self(rgba))
        } else {
            Err(TweenError::InvalidValue)
        }
    }
    pub fn to_array(self) -> [f32; 4] {
        self.0
    }
}

impl TweenType for TweenColor {
    const KIND: TweenValueKind = TweenValueKind::Color;
    fn into_value(self) -> TweenValue {
        TweenValue::Color(self.0.into())
    }
    fn from_value(value: TweenValue) -> Option<Self> {
        if let TweenValue::Color(value) = value {
            Self::from_array(value.to_array()).ok()
        } else {
            None
        }
    }
}

/// The bounded color and unrestricted vector forms of an RGBA target.
pub trait TweenRgba: TweenType {}
impl TweenRgba for TweenColor {}
impl TweenRgba for glam::Vec4 {}
