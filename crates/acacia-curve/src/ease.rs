use alloc::vec::Vec;
use core::f32::consts::PI;

use libm::{asin, atan2, ceil, cosf, expf, floor, floorf, pow, powf, sin, sinf, sqrt, sqrtf};
use serde::{Deserialize, Serialize};

use crate::CurveError;

/// Where a [`Ease::Steps`] staircase jumps within each step interval.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StepPosition {
    JumpStart = 0,
    JumpEnd = 1,
    JumpNone = 2,
    JumpBoth = 3,
}

impl StepPosition {
    #[doc(hidden)]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::JumpStart),
            1 => Some(Self::JumpEnd),
            2 => Some(Self::JumpNone),
            3 => Some(Self::JumpBoth),
            _ => None,
        }
    }

    pub(crate) const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::JumpStart),
            1 => Some(Self::JumpEnd),
            2 => Some(Self::JumpNone),
            3 => Some(Self::JumpBoth),
            _ => None,
        }
    }
}

/// Direction for parameterized [`Ease::Back`] and [`Ease::Elastic`] curves.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EaseDirection {
    In = 0,
    Out = 1,
    InOut = 2,
}

impl EaseDirection {
    #[doc(hidden)]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::In),
            1 => Some(Self::Out),
            2 => Some(Self::InOut),
            _ => None,
        }
    }

    pub(crate) const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::In),
            1 => Some(Self::Out),
            2 => Some(Self::InOut),
            _ => None,
        }
    }
}

/// Fixed 20-byte POD wire representation of [`Ease`] shared by FFI and the UI ABI.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EaseWire {
    pub tag: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
}

/// Canonical easing function shared by scripts, tweening, UI transitions/keyframes, animation blends,
/// and camera blends.
///
/// CSS keywords (`ease`, `ease-in`, `ease-out`, `ease-in-out`) are named [`Ease::CubicBezier`] presets
/// rather than distinct variants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    #[default]
    Linear,
    InSine,
    OutSine,
    InOutSine,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    InExpo,
    OutExpo,
    InOutExpo,
    InCirc,
    OutCirc,
    InOutCirc,
    InBack,
    OutBack,
    InOutBack,
    InElastic,
    OutElastic,
    InOutElastic,
    InBounce,
    OutBounce,
    InOutBounce,
    /// Damped-oscillation approximation anchored at endpoints `f(0) = 0` and `f(1) = 1`.
    Spring,
    Back {
        direction: EaseDirection,
        overshoot: f32,
    },
    Elastic {
        direction: EaseDirection,
        amplitude: f32,
        period: f32,
    },
    CubicBezier {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    Steps {
        count: u32,
        position: StepPosition,
    },
}

const TAG_LINEAR: u32 = 0;
const TAG_SPRING: u32 = 31;
const TAG_BACK: u32 = 32;
const TAG_ELASTIC: u32 = 33;
const TAG_CUBIC_BEZIER: u32 = 34;
const TAG_STEPS: u32 = 35;

const BACK_C1: f32 = 1.70158;
const BACK_C2: f32 = BACK_C1 * 1.525;
const BACK_C3: f32 = BACK_C1 + 1.0;

const ELASTIC_C4: f32 = (2.0 * PI) / 3.0;
const ELASTIC_C5: f32 = (2.0 * PI) / 4.5;

const BOUNCE_N1: f32 = 7.5625;
const BOUNCE_D1: f32 = 2.75;

impl Ease {
    /// CSS `ease`: `cubic-bezier(0.25, 0.1, 0.25, 1.0)`.
    pub const CSS_EASE: Self = Self::CubicBezier {
        x1: 0.25,
        y1: 0.1,
        x2: 0.25,
        y2: 1.0,
    };
    /// CSS `ease-in`: `cubic-bezier(0.42, 0.0, 1.0, 1.0)`.
    pub const EASE_IN: Self = Self::CubicBezier {
        x1: 0.42,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    };
    /// CSS `ease-out`: `cubic-bezier(0.0, 0.0, 0.58, 1.0)`.
    pub const EASE_OUT: Self = Self::CubicBezier {
        x1: 0.0,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };
    /// CSS `ease-in-out`: `cubic-bezier(0.42, 0.0, 0.58, 1.0)`.
    pub const EASE_IN_OUT: Self = Self::CubicBezier {
        x1: 0.42,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };
    /// Hermite smoothstep `t * t * (3 - 2 * t)` as `cubic-bezier(1/3, 0, 2/3, 1)`.
    pub const SMOOTH_STEP: Self = Self::CubicBezier {
        x1: 1.0 / 3.0,
        y1: 0.0,
        x2: 2.0 / 3.0,
        y2: 1.0,
    };

    /// Total number of parameterless built-in easing variants (`Linear`, 30 Penner, `Spring`).
    pub const BUILT_IN_COUNT: usize = 32;

    /// All 32 built-in variants in canonical tag order (`0..=31`).
    pub const BUILT_IN_ALL: [Self; Self::BUILT_IN_COUNT] = [
        Self::Linear,
        Self::InSine,
        Self::OutSine,
        Self::InOutSine,
        Self::InQuad,
        Self::OutQuad,
        Self::InOutQuad,
        Self::InCubic,
        Self::OutCubic,
        Self::InOutCubic,
        Self::InQuart,
        Self::OutQuart,
        Self::InOutQuart,
        Self::InQuint,
        Self::OutQuint,
        Self::InOutQuint,
        Self::InExpo,
        Self::OutExpo,
        Self::InOutExpo,
        Self::InCirc,
        Self::OutCirc,
        Self::InOutCirc,
        Self::InBack,
        Self::OutBack,
        Self::InOutBack,
        Self::InElastic,
        Self::OutElastic,
        Self::InOutElastic,
        Self::InBounce,
        Self::OutBounce,
        Self::InOutBounce,
        Self::Spring,
    ];

    /// Construct a parameterized [`Ease::Back`] variant after validating `overshoot`.
    pub fn back(direction: EaseDirection, overshoot: f32) -> Result<Self, CurveError> {
        if !overshoot.is_finite() {
            return Err(CurveError::NonFiniteValue);
        }
        if overshoot < 0.0 {
            return Err(CurveError::NegativeOvershoot);
        }
        Ok(Self::Back { direction, overshoot })
    }

    pub fn in_back(overshoot: f32) -> Result<Self, CurveError> {
        Self::back(EaseDirection::In, overshoot)
    }

    pub fn out_back(overshoot: f32) -> Result<Self, CurveError> {
        Self::back(EaseDirection::Out, overshoot)
    }

    pub fn in_out_back(overshoot: f32) -> Result<Self, CurveError> {
        Self::back(EaseDirection::InOut, overshoot)
    }

    /// Construct a parameterized [`Ease::Elastic`] variant after validating `amplitude` and `period`.
    pub fn elastic(direction: EaseDirection, amplitude: f32, period: f32) -> Result<Self, CurveError> {
        if !amplitude.is_finite() || !period.is_finite() {
            return Err(CurveError::NonFiniteValue);
        }
        if amplitude <= 0.0 {
            return Err(CurveError::InvalidAmplitude);
        }
        if period <= 0.0 {
            return Err(CurveError::InvalidPeriod);
        }
        Ok(Self::Elastic {
            direction,
            amplitude,
            period,
        })
    }

    pub fn in_elastic(amplitude: f32, period: f32) -> Result<Self, CurveError> {
        Self::elastic(EaseDirection::In, amplitude, period)
    }

    pub fn out_elastic(amplitude: f32, period: f32) -> Result<Self, CurveError> {
        Self::elastic(EaseDirection::Out, amplitude, period)
    }

    pub fn in_out_elastic(amplitude: f32, period: f32) -> Result<Self, CurveError> {
        Self::elastic(EaseDirection::InOut, amplitude, period)
    }

    /// Construct an [`Ease::CubicBezier`] after checking finiteness and `x1, x2 in [0, 1]`.
    pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> Result<Self, CurveError> {
        if !x1.is_finite() || !y1.is_finite() || !x2.is_finite() || !y2.is_finite() {
            return Err(CurveError::NonFiniteValue);
        }
        if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
            return Err(CurveError::InvalidBezierX);
        }
        Ok(Self::CubicBezier { x1, y1, x2, y2 })
    }

    /// Construct an [`Ease::Steps`] after validating `count >= 1` (`>= 2` for [`StepPosition::JumpNone`]).
    pub const fn steps(count: u32, position: StepPosition) -> Result<Self, CurveError> {
        let min = match position {
            StepPosition::JumpNone => 2,
            _ => 1,
        };
        if count < min {
            return Err(CurveError::InvalidStepCount);
        }
        Ok(Self::Steps { count, position })
    }

    /// Validate any parameter invariants if an instance was built directly from struct fields.
    pub fn validate(self) -> Result<Self, CurveError> {
        match self {
            Self::Back { direction, overshoot } => Self::back(direction, overshoot),
            Self::Elastic {
                direction,
                amplitude,
                period,
            } => Self::elastic(direction, amplitude, period),
            Self::CubicBezier { x1, y1, x2, y2 } => Self::cubic_bezier(x1, y1, x2, y2),
            Self::Steps { count, position } => Self::steps(count, position),
            _ => Ok(self),
        }
    }

    pub fn is_valid(self) -> bool {
        self.validate().is_ok()
    }

    pub const fn from_built_in_index(index: u8) -> Option<Self> {
        if (index as usize) < Self::BUILT_IN_COUNT {
            Some(Self::BUILT_IN_ALL[index as usize])
        } else {
            None
        }
    }

    pub(crate) const fn built_in_index(self) -> Option<u8> {
        match self {
            Self::Linear => Some(0),
            Self::InSine => Some(1),
            Self::OutSine => Some(2),
            Self::InOutSine => Some(3),
            Self::InQuad => Some(4),
            Self::OutQuad => Some(5),
            Self::InOutQuad => Some(6),
            Self::InCubic => Some(7),
            Self::OutCubic => Some(8),
            Self::InOutCubic => Some(9),
            Self::InQuart => Some(10),
            Self::OutQuart => Some(11),
            Self::InOutQuart => Some(12),
            Self::InQuint => Some(13),
            Self::OutQuint => Some(14),
            Self::InOutQuint => Some(15),
            Self::InExpo => Some(16),
            Self::OutExpo => Some(17),
            Self::InOutExpo => Some(18),
            Self::InCirc => Some(19),
            Self::OutCirc => Some(20),
            Self::InOutCirc => Some(21),
            Self::InBack => Some(22),
            Self::OutBack => Some(23),
            Self::InOutBack => Some(24),
            Self::InElastic => Some(25),
            Self::OutElastic => Some(26),
            Self::InOutElastic => Some(27),
            Self::InBounce => Some(28),
            Self::OutBounce => Some(29),
            Self::InOutBounce => Some(30),
            Self::Spring => Some(31),
            Self::Back { .. } | Self::Elastic { .. } | Self::CubicBezier { .. } | Self::Steps { .. } => None,
        }
    }

    pub const fn built_in_name(self) -> Option<&'static str> {
        match self {
            Self::Linear => Some("Linear"),
            Self::InSine => Some("InSine"),
            Self::OutSine => Some("OutSine"),
            Self::InOutSine => Some("InOutSine"),
            Self::InQuad => Some("InQuad"),
            Self::OutQuad => Some("OutQuad"),
            Self::InOutQuad => Some("InOutQuad"),
            Self::InCubic => Some("InCubic"),
            Self::OutCubic => Some("OutCubic"),
            Self::InOutCubic => Some("InOutCubic"),
            Self::InQuart => Some("InQuart"),
            Self::OutQuart => Some("OutQuart"),
            Self::InOutQuart => Some("InOutQuart"),
            Self::InQuint => Some("InQuint"),
            Self::OutQuint => Some("OutQuint"),
            Self::InOutQuint => Some("InOutQuint"),
            Self::InExpo => Some("InExpo"),
            Self::OutExpo => Some("OutExpo"),
            Self::InOutExpo => Some("InOutExpo"),
            Self::InCirc => Some("InCirc"),
            Self::OutCirc => Some("OutCirc"),
            Self::InOutCirc => Some("InOutCirc"),
            Self::InBack => Some("InBack"),
            Self::OutBack => Some("OutBack"),
            Self::InOutBack => Some("InOutBack"),
            Self::InElastic => Some("InElastic"),
            Self::OutElastic => Some("OutElastic"),
            Self::InOutElastic => Some("InOutElastic"),
            Self::InBounce => Some("InBounce"),
            Self::OutBounce => Some("OutBounce"),
            Self::InOutBounce => Some("InOutBounce"),
            Self::Spring => Some("Spring"),
            _ => None,
        }
    }

    /// Resolve a canonical variant name (`Linear`, `InOutQuad`, ...) or CSS timing keyword
    /// (`linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Linear" | "linear" => Some(Self::Linear),
            "ease" => Some(Self::CSS_EASE),
            "ease-in" => Some(Self::EASE_IN),
            "ease-out" => Some(Self::EASE_OUT),
            "ease-in-out" => Some(Self::EASE_IN_OUT),
            "InSine" | "in_sine" => Some(Self::InSine),
            "OutSine" | "out_sine" => Some(Self::OutSine),
            "InOutSine" | "in_out_sine" => Some(Self::InOutSine),
            "InQuad" | "in_quad" => Some(Self::InQuad),
            "OutQuad" | "out_quad" => Some(Self::OutQuad),
            "InOutQuad" | "in_out_quad" => Some(Self::InOutQuad),
            "InCubic" | "in_cubic" => Some(Self::InCubic),
            "OutCubic" | "out_cubic" => Some(Self::OutCubic),
            "InOutCubic" | "in_out_cubic" => Some(Self::InOutCubic),
            "InQuart" | "in_quart" => Some(Self::InQuart),
            "OutQuart" | "out_quart" => Some(Self::OutQuart),
            "InOutQuart" | "in_out_quart" => Some(Self::InOutQuart),
            "InQuint" | "in_quint" => Some(Self::InQuint),
            "OutQuint" | "out_quint" => Some(Self::OutQuint),
            "InOutQuint" | "in_out_quint" => Some(Self::InOutQuint),
            "InExpo" | "in_expo" => Some(Self::InExpo),
            "OutExpo" | "out_expo" => Some(Self::OutExpo),
            "InOutExpo" | "in_out_expo" => Some(Self::InOutExpo),
            "InCirc" | "in_circ" => Some(Self::InCirc),
            "OutCirc" | "out_circ" => Some(Self::OutCirc),
            "InOutCirc" | "in_out_circ" => Some(Self::InOutCirc),
            "InBack" | "in_back" => Some(Self::InBack),
            "OutBack" | "out_back" => Some(Self::OutBack),
            "InOutBack" | "in_out_back" => Some(Self::InOutBack),
            "InElastic" | "in_elastic" => Some(Self::InElastic),
            "OutElastic" | "out_elastic" => Some(Self::OutElastic),
            "InOutElastic" | "in_out_elastic" => Some(Self::InOutElastic),
            "InBounce" | "in_bounce" => Some(Self::InBounce),
            "OutBounce" | "out_bounce" => Some(Self::OutBounce),
            "InOutBounce" | "in_out_bounce" => Some(Self::InOutBounce),
            "Spring" | "spring" => Some(Self::Spring),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub const fn to_wire(self) -> EaseWire {
        match self {
            Self::Back { direction, overshoot } => EaseWire {
                tag: TAG_BACK,
                a: direction as u32,
                b: overshoot.to_bits(),
                c: 0,
                d: 0,
            },
            Self::Elastic {
                direction,
                amplitude,
                period,
            } => EaseWire {
                tag: TAG_ELASTIC,
                a: direction as u32,
                b: amplitude.to_bits(),
                c: period.to_bits(),
                d: 0,
            },
            Self::CubicBezier { x1, y1, x2, y2 } => EaseWire {
                tag: TAG_CUBIC_BEZIER,
                a: x1.to_bits(),
                b: y1.to_bits(),
                c: x2.to_bits(),
                d: y2.to_bits(),
            },
            Self::Steps { count, position } => EaseWire {
                tag: TAG_STEPS,
                a: count,
                b: position as u32,
                c: 0,
                d: 0,
            },
            other => {
                let tag = match other.built_in_index() {
                    Some(index) => index as u32,
                    None => TAG_LINEAR,
                };
                EaseWire {
                    tag,
                    a: 0,
                    b: 0,
                    c: 0,
                    d: 0,
                }
            }
        }
    }

    #[doc(hidden)]
    pub fn from_wire(wire: EaseWire) -> Result<Self, CurveError> {
        match wire.tag {
            0..=TAG_SPRING => {
                if wire.a != 0 || wire.b != 0 || wire.c != 0 || wire.d != 0 {
                    return Err(CurveError::InvalidWireTag);
                }
                Self::from_built_in_index(wire.tag as u8).ok_or(CurveError::InvalidWireTag)
            }
            TAG_BACK => {
                if wire.c != 0 || wire.d != 0 {
                    return Err(CurveError::InvalidWireTag);
                }
                let direction = EaseDirection::from_u32(wire.a).ok_or(CurveError::InvalidWireTag)?;
                Self::back(direction, f32::from_bits(wire.b))
            }
            TAG_ELASTIC => {
                if wire.d != 0 {
                    return Err(CurveError::InvalidWireTag);
                }
                let direction = EaseDirection::from_u32(wire.a).ok_or(CurveError::InvalidWireTag)?;
                Self::elastic(direction, f32::from_bits(wire.b), f32::from_bits(wire.c))
            }
            TAG_CUBIC_BEZIER => Self::cubic_bezier(
                f32::from_bits(wire.a),
                f32::from_bits(wire.b),
                f32::from_bits(wire.c),
                f32::from_bits(wire.d),
            ),
            TAG_STEPS => {
                if wire.c != 0 || wire.d != 0 {
                    return Err(CurveError::InvalidWireTag);
                }
                let position = StepPosition::from_u32(wire.b).ok_or(CurveError::InvalidWireTag)?;
                Self::steps(wire.a, position)
            }
            _ => Err(CurveError::InvalidWireTag),
        }
    }

    /// Evaluate the easing curve at normalized progress `t`, clamping finite inputs to `[0, 1]`.
    #[inline]
    pub fn evaluate(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        self.evaluate_unit(t.clamp(0.0, 1.0))
    }

    /// Strictly validate parameters and reject non-finite inputs before evaluating.
    #[inline]
    pub fn try_evaluate(self, t: f32) -> Result<f32, CurveError> {
        self.validate()?;
        if !t.is_finite() {
            return Err(CurveError::NonFiniteTime);
        }
        Ok(self.evaluate_unit(t.clamp(0.0, 1.0)))
    }

    #[inline]
    fn evaluate_unit(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::InSine => 1.0 - cosf(t * PI / 2.0),
            Self::OutSine => sinf(t * PI / 2.0),
            Self::InOutSine => -(cosf(PI * t) - 1.0) / 2.0,
            Self::InQuad => t * t,
            Self::OutQuad => {
                let u = 1.0 - t;
                1.0 - u * u
            }
            Self::InOutQuad => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    let u = -2.0 * t + 2.0;
                    1.0 - (u * u) / 2.0
                }
            }
            Self::InCubic => t * t * t,
            Self::OutCubic => {
                let u = 1.0 - t;
                1.0 - u * u * u
            }
            Self::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let u = -2.0 * t + 2.0;
                    1.0 - (u * u * u) / 2.0
                }
            }
            Self::InQuart => t * t * t * t,
            Self::OutQuart => {
                let u = 1.0 - t;
                1.0 - u * u * u * u
            }
            Self::InOutQuart => {
                if t < 0.5 {
                    8.0 * t * t * t * t
                } else {
                    let u = -2.0 * t + 2.0;
                    1.0 - (u * u * u * u) / 2.0
                }
            }
            Self::InQuint => t * t * t * t * t,
            Self::OutQuint => {
                let u = 1.0 - t;
                1.0 - u * u * u * u * u
            }
            Self::InOutQuint => {
                if t < 0.5 {
                    16.0 * t * t * t * t * t
                } else {
                    let u = -2.0 * t + 2.0;
                    1.0 - (u * u * u * u * u) / 2.0
                }
            }
            Self::InExpo => {
                if t == 0.0 {
                    0.0
                } else {
                    powf(2.0, 10.0 * t - 10.0)
                }
            }
            Self::OutExpo => {
                if t == 1.0 {
                    1.0
                } else {
                    1.0 - powf(2.0, -10.0 * t)
                }
            }
            Self::InOutExpo => {
                if t == 0.0 {
                    0.0
                } else if t == 1.0 {
                    1.0
                } else if t < 0.5 {
                    powf(2.0, 20.0 * t - 10.0) / 2.0
                } else {
                    (2.0 - powf(2.0, -20.0 * t + 10.0)) / 2.0
                }
            }
            Self::InCirc => 1.0 - sqrtf((1.0 - t * t).max(0.0)),
            Self::OutCirc => {
                let u = t - 1.0;
                sqrtf((1.0 - u * u).max(0.0))
            }
            Self::InOutCirc => {
                if t < 0.5 {
                    let u = 2.0 * t;
                    (1.0 - sqrtf((1.0 - u * u).max(0.0))) / 2.0
                } else {
                    let u = -2.0 * t + 2.0;
                    (sqrtf((1.0 - u * u).max(0.0)) + 1.0) / 2.0
                }
            }
            Self::InBack => BACK_C3 * t * t * t - BACK_C1 * t * t,
            Self::OutBack => {
                let u = t - 1.0;
                1.0 + BACK_C3 * u * u * u + BACK_C1 * u * u
            }
            Self::InOutBack => {
                if t < 0.5 {
                    let x = 2.0 * t;
                    (x * x * ((BACK_C2 + 1.0) * x - BACK_C2)) / 2.0
                } else {
                    let x = 2.0 * t - 2.0;
                    (x * x * ((BACK_C2 + 1.0) * x + BACK_C2) + 2.0) / 2.0
                }
            }
            Self::InElastic => {
                if t == 0.0 {
                    0.0
                } else if t == 1.0 {
                    1.0
                } else {
                    -powf(2.0, 10.0 * t - 10.0) * sinf((t * 10.0 - 10.75) * ELASTIC_C4)
                }
            }
            Self::OutElastic => {
                if t == 0.0 {
                    0.0
                } else if t == 1.0 {
                    1.0
                } else {
                    powf(2.0, -10.0 * t) * sinf((t * 10.0 - 0.75) * ELASTIC_C4) + 1.0
                }
            }
            Self::InOutElastic => {
                if t == 0.0 {
                    0.0
                } else if t == 1.0 {
                    1.0
                } else if t < 0.5 {
                    -(powf(2.0, 20.0 * t - 10.0) * sinf((20.0 * t - 11.125) * ELASTIC_C5)) / 2.0
                } else {
                    (powf(2.0, -20.0 * t + 10.0) * sinf((20.0 * t - 11.125) * ELASTIC_C5)) / 2.0 + 1.0
                }
            }
            Self::InBounce => 1.0 - out_bounce(1.0 - t),
            Self::OutBounce => out_bounce(t),
            Self::InOutBounce => {
                if t < 0.5 {
                    (1.0 - out_bounce(1.0 - 2.0 * t)) / 2.0
                } else {
                    (1.0 + out_bounce(2.0 * t - 1.0)) / 2.0
                }
            }
            Self::Spring => spring(t),
            Self::Back { direction, overshoot } => eval_back(direction, overshoot, t),
            Self::Elastic {
                direction,
                amplitude,
                period,
            } => eval_elastic(direction, amplitude, period, t),
            Self::CubicBezier { x1, y1, x2, y2 } => cubic_bezier(x1, y1, x2, y2, t),
            Self::Steps { count, position } => stepped(count, position, t),
        }
    }

    /// Append critical/discontinuity points in `[0, 1]` where monotonicity changes, for exact
    /// event/callback scheduling over non-monotonic eases.
    #[doc(hidden)]
    pub fn push_critical_points(self, points: &mut Vec<f64>) -> Result<(), CurveError> {
        match self {
            Self::InBack => push_back_points(EaseDirection::In, f64::from(BACK_C1), points),
            Self::OutBack => push_back_points(EaseDirection::Out, f64::from(BACK_C1), points),
            Self::InOutBack => push_back_points(EaseDirection::InOut, f64::from(BACK_C1), points),
            Self::Back { direction, overshoot } => push_back_points(direction, f64::from(overshoot), points),
            Self::InElastic => push_elastic_points(EaseDirection::In, 1.0, 0.3, points)?,
            Self::OutElastic => push_elastic_points(EaseDirection::Out, 1.0, 0.3, points)?,
            Self::InOutElastic => push_elastic_points(EaseDirection::InOut, 1.0, 0.45, points)?,
            Self::Elastic {
                direction,
                amplitude,
                period,
            } => push_elastic_points(direction, f64::from(amplitude), f64::from(period), points)?,
            Self::InBounce | Self::OutBounce | Self::InOutBounce => {
                for value in [1.0, 1.5, 2.0, 2.25, 2.5, 2.625] {
                    let t = value / 2.75;
                    match self {
                        Self::InBounce => points.push(1.0 - t),
                        Self::OutBounce => points.push(t),
                        _ => {
                            points.push((1.0 - t) * 0.5);
                            points.push((1.0 + t) * 0.5);
                        }
                    }
                }
            }
            Self::Spring => {
                let w = core::f64::consts::PI * 4.5;
                for n in 0..6 {
                    points.push((atan2(-6.0, w) + n as f64 * core::f64::consts::PI) / w);
                }
            }
            Self::CubicBezier { x1, y1, x2, y2 } => {
                push_bezier_y_extrema(x1, y1, x2, y2, points);
            }
            Self::Steps { count, .. } if count > 1 && count <= 65_536 => {
                let denom = count as f64;
                for i in 1..count {
                    let boundary = i as f64 / denom;
                    points.push(boundary);
                    points.push((boundary as f32).next_down() as f64);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[inline]
fn out_bounce(t: f32) -> f32 {
    if t < 1.0 / BOUNCE_D1 {
        BOUNCE_N1 * t * t
    } else if t < 2.0 / BOUNCE_D1 {
        let x = t - 1.5 / BOUNCE_D1;
        BOUNCE_N1 * x * x + 0.75
    } else if t < 2.5 / BOUNCE_D1 {
        let x = t - 2.25 / BOUNCE_D1;
        BOUNCE_N1 * x * x + 0.9375
    } else {
        let x = t - 2.625 / BOUNCE_D1;
        BOUNCE_N1 * x * x + 0.984375
    }
}

#[inline]
fn spring(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let g = |x: f32| 1.0 - cosf(x * PI * 4.5) * expf(-x * 6.0);
    let g0 = g(0.0);
    let g1 = g(1.0);
    (g(t) - g0) / (g1 - g0)
}

fn eval_back(direction: EaseDirection, overshoot: f32, time: f32) -> f32 {
    if time == 0.0 || time == 1.0 {
        return time;
    }
    let t = f64::from(time);
    let s = f64::from(overshoot);
    let back = |t: f64, s: f64| t * t * ((s + 1.0) * t - s);
    (match direction {
        EaseDirection::In => back(t, s),
        EaseDirection::Out => 1.0 - back(1.0 - t, s),
        EaseDirection::InOut if t < 0.5 => back(2.0 * t, s * 1.525) / 2.0,
        EaseDirection::InOut => 1.0 - back(2.0 - 2.0 * t, s * 1.525) / 2.0,
    }) as f32
}

fn eval_elastic(direction: EaseDirection, amplitude: f32, period: f32, time: f32) -> f32 {
    if time == 0.0 || time == 1.0 {
        return time;
    }
    let t = f64::from(time);
    let a = f64::from(amplitude).max(1.0);
    let p = f64::from(period);
    let phase = asin(1.0 / a);
    let elastic = |t: f64| -a * pow(2.0, 10.0 * (t - 1.0)) * sin((t - 1.0) * core::f64::consts::TAU / p - phase);
    (match direction {
        EaseDirection::In => elastic(t),
        EaseDirection::Out => 1.0 - elastic(1.0 - t),
        EaseDirection::InOut if t < 0.5 => elastic(2.0 * t) / 2.0,
        EaseDirection::InOut => 1.0 - elastic(2.0 - 2.0 * t) / 2.0,
    }) as f32
}

#[inline]
fn bezier_component(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn bezier_slope(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }

    let mut u = t;
    for _ in 0..8 {
        let x = bezier_component(x1, x2, u);
        let dx = x - t;
        if dx.abs() < 1e-6 {
            return bezier_component(y1, y2, u);
        }
        let slope = bezier_slope(x1, x2, u);
        if slope.abs() < 1e-6 {
            break;
        }
        u = (u - dx / slope).clamp(0.0, 1.0);
    }

    let residual = (bezier_component(x1, x2, u) - t).abs();
    if residual > 1e-4 {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        for _ in 0..20 {
            u = (lo + hi) * 0.5;
            let x = bezier_component(x1, x2, u);
            if x < t {
                lo = u;
            } else {
                hi = u;
            }
        }
        u = (lo + hi) * 0.5;
    }

    bezier_component(y1, y2, u)
}

fn stepped(count: u32, position: StepPosition, t: f32) -> f32 {
    if count == 0 || (position == StepPosition::JumpNone && count < 2) {
        return 0.0;
    }
    let count = count as f32;
    let climbed = floorf(t * count);
    let value = match position {
        StepPosition::JumpStart => (climbed + 1.0) / count,
        StepPosition::JumpEnd => climbed / count,
        StepPosition::JumpNone => climbed / (count - 1.0),
        StepPosition::JumpBoth => (climbed + 1.0) / (count + 1.0),
    };
    value.clamp(0.0, 1.0)
}

fn push_directional(direction: EaseDirection, time: f64, points: &mut Vec<f64>) {
    match direction {
        EaseDirection::In => points.push(time),
        EaseDirection::Out => points.push(1.0 - time),
        EaseDirection::InOut => {
            points.push(time * 0.5);
            points.push(1.0 - time * 0.5);
        }
    }
}

fn push_back_points(direction: EaseDirection, mut overshoot: f64, points: &mut Vec<f64>) {
    if direction == EaseDirection::InOut {
        overshoot *= 1.525;
    }
    push_directional(direction, 2.0 * overshoot / (3.0 * (overshoot + 1.0)), points);
}

fn push_elastic_points(
    direction: EaseDirection,
    amplitude: f64,
    period: f64,
    points: &mut Vec<f64>,
) -> Result<(), CurveError> {
    let w = core::f64::consts::TAU / period;
    let phase = asin(1.0 / amplitude.max(1.0));
    let theta = atan2(-w, 10.0 * core::f64::consts::LN_2);
    let lower = ceil((-w - phase - theta) / core::f64::consts::PI);
    let upper = floor((-phase - theta) / core::f64::consts::PI);
    if upper - lower > 65_536.0 {
        return Err(CurveError::TooManyKeys);
    }
    for index in 0..=(upper - lower).max(0.0) as usize {
        let t = 1.0 + (theta + (lower + index as f64) * core::f64::consts::PI + phase) / w;
        if t > 0.0 && t < 1.0 {
            push_directional(direction, t, points);
        }
    }
    Ok(())
}

fn push_bezier_y_extrema(x1: f32, y1: f32, x2: f32, y2: f32, points: &mut Vec<f64>) {
    let y1 = f64::from(y1);
    let y2 = f64::from(y2);
    let a = 3.0 * (1.0 + 3.0 * y1 - 3.0 * y2);
    let b = 6.0 * (y2 - 2.0 * y1);
    let c = 3.0 * y1;
    let mut push_u = |u: f64| {
        if u > 0.0 && u < 1.0 {
            points.push(f64::from(bezier_component(x1, x2, u as f32)));
        }
    };
    if a.abs() < 1e-12 {
        if b.abs() >= 1e-12 {
            push_u(-c / b);
        }
        return;
    }
    let disc = b * b - 4.0 * a * c;
    if disc >= 0.0 {
        let root = sqrt(disc);
        push_u((-b + root) / (2.0 * a));
        push_u((-b - root) / (2.0 * a));
    }
}
