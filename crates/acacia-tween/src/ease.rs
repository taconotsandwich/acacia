//! Easing functions (see spec 7f §4.3).

use core::f32::consts::PI;

/// Identifies one of the 26 standard easing functions (Penner equations).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EaseKind {
    Linear = 0,
    InSine = 1,
    OutSine = 2,
    InOutSine = 3,
    InQuad = 4,
    OutQuad = 5,
    InOutQuad = 6,
    InCubic = 7,
    OutCubic = 8,
    InOutCubic = 9,
    InQuart = 10,
    OutQuart = 11,
    InOutQuart = 12,
    InExpo = 13,
    OutExpo = 14,
    InOutExpo = 15,
    /// Back ease overshoots before settling; constants c1 = 1.70158, c3 = c1 + 1.
    InBack = 16,
    OutBack = 17,
    InOutBack = 18,
    /// Elastic ease oscillates around the endpoints with exponential decay.
    InElastic = 19,
    OutElastic = 20,
    InOutElastic = 21,
    /// Bounce ease emulates a decaying ball bounce via piecewise quadratics.
    InBounce = 22,
    OutBounce = 23,
    InOutBounce = 24,
    /// Damped-oscillation approximation: `1 - cos(t * π * 4.5) * exp(-t * 6)`,
    /// anchored so f(0) = 0 and f(1) = 1 exactly. Not a physical spring solver.
    Spring = 25,
}

impl EaseKind {
    /// All variants in discriminant order. Useful for tests and iteration.
    pub const ALL: [EaseKind; 26] = [
        EaseKind::Linear,
        EaseKind::InSine,
        EaseKind::OutSine,
        EaseKind::InOutSine,
        EaseKind::InQuad,
        EaseKind::OutQuad,
        EaseKind::InOutQuad,
        EaseKind::InCubic,
        EaseKind::OutCubic,
        EaseKind::InOutCubic,
        EaseKind::InQuart,
        EaseKind::OutQuart,
        EaseKind::InOutQuart,
        EaseKind::InExpo,
        EaseKind::OutExpo,
        EaseKind::InOutExpo,
        EaseKind::InBack,
        EaseKind::OutBack,
        EaseKind::InOutBack,
        EaseKind::InElastic,
        EaseKind::OutElastic,
        EaseKind::InOutElastic,
        EaseKind::InBounce,
        EaseKind::OutBounce,
        EaseKind::InOutBounce,
        EaseKind::Spring,
    ];

    /// Returns the function pointer implementing this easing variant.
    #[inline]
    pub fn func(self) -> fn(f32) -> f32 {
        match self {
            EaseKind::Linear => linear,
            EaseKind::InSine => in_sine,
            EaseKind::OutSine => out_sine,
            EaseKind::InOutSine => in_out_sine,
            EaseKind::InQuad => in_quad,
            EaseKind::OutQuad => out_quad,
            EaseKind::InOutQuad => in_out_quad,
            EaseKind::InCubic => in_cubic,
            EaseKind::OutCubic => out_cubic,
            EaseKind::InOutCubic => in_out_cubic,
            EaseKind::InQuart => in_quart,
            EaseKind::OutQuart => out_quart,
            EaseKind::InOutQuart => in_out_quart,
            EaseKind::InExpo => in_expo,
            EaseKind::OutExpo => out_expo,
            EaseKind::InOutExpo => in_out_expo,
            EaseKind::InBack => in_back,
            EaseKind::OutBack => out_back,
            EaseKind::InOutBack => in_out_back,
            EaseKind::InElastic => in_elastic,
            EaseKind::OutElastic => out_elastic,
            EaseKind::InOutElastic => in_out_elastic,
            EaseKind::InBounce => in_bounce,
            EaseKind::OutBounce => out_bounce,
            EaseKind::InOutBounce => in_out_bounce,
            EaseKind::Spring => spring,
        }
    }
}

// Back-ease constants per standard Penner forms.
const BACK_C1: f32 = 1.70158;
const BACK_C2: f32 = BACK_C1 * 1.525;
const BACK_C3: f32 = BACK_C1 + 1.0;

// Elastic constants: c4 = 2π/3, c5 = 2π/4.5.
const ELASTIC_C4: f32 = (2.0 * PI) / 3.0;
const ELASTIC_C5: f32 = (2.0 * PI) / 4.5;

// Bounce piecewise constants.
const BOUNCE_N1: f32 = 7.5625;
const BOUNCE_D1: f32 = 2.75;

#[inline]
pub fn linear(t: f32) -> f32 {
    t
}

#[inline]
pub fn in_sine(t: f32) -> f32 {
    1.0 - (t * PI / 2.0).cos()
}

#[inline]
pub fn out_sine(t: f32) -> f32 {
    (t * PI / 2.0).sin()
}

#[inline]
pub fn in_out_sine(t: f32) -> f32 {
    -((PI * t).cos() - 1.0) / 2.0
}

#[inline]
pub fn in_quad(t: f32) -> f32 {
    t * t
}

#[inline]
pub fn out_quad(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u
}

#[inline]
pub fn in_out_quad(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u) / 2.0
    }
}

#[inline]
pub fn in_cubic(t: f32) -> f32 {
    t * t * t
}

#[inline]
pub fn out_cubic(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u * u
}

#[inline]
pub fn in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u * u) / 2.0
    }
}

#[inline]
pub fn in_quart(t: f32) -> f32 {
    t * t * t * t
}

#[inline]
pub fn out_quart(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u * u * u
}

#[inline]
pub fn in_out_quart(t: f32) -> f32 {
    if t < 0.5 {
        8.0 * t * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u * u * u) / 2.0
    }
}

#[inline]
pub fn in_expo(t: f32) -> f32 {
    if t == 0.0 {
        0.0
    } else {
        (2.0_f32).powf(10.0 * t - 10.0)
    }
}

#[inline]
pub fn out_expo(t: f32) -> f32 {
    if t == 1.0 {
        1.0
    } else {
        1.0 - (2.0_f32).powf(-10.0 * t)
    }
}

#[inline]
pub fn in_out_expo(t: f32) -> f32 {
    if t == 0.0 {
        0.0
    } else if t == 1.0 {
        1.0
    } else if t < 0.5 {
        (2.0_f32).powf(20.0 * t - 10.0) / 2.0
    } else {
        (2.0 - (2.0_f32).powf(-20.0 * t + 10.0)) / 2.0
    }
}

#[inline]
pub fn in_back(t: f32) -> f32 {
    BACK_C3 * t * t * t - BACK_C1 * t * t
}

#[inline]
pub fn out_back(t: f32) -> f32 {
    let u = t - 1.0;
    1.0 + BACK_C3 * u * u * u + BACK_C1 * u * u
}

#[inline]
pub fn in_out_back(t: f32) -> f32 {
    if t < 0.5 {
        let x = 2.0 * t;
        (x * x * ((BACK_C2 + 1.0) * x - BACK_C2)) / 2.0
    } else {
        let x = 2.0 * t - 2.0;
        (x * x * ((BACK_C2 + 1.0) * x + BACK_C2) + 2.0) / 2.0
    }
}

#[inline]
pub fn in_elastic(t: f32) -> f32 {
    if t == 0.0 {
        0.0
    } else if t == 1.0 {
        1.0
    } else {
        -(2.0_f32).powf(10.0 * t - 10.0) * ((t * 10.0 - 10.75) * ELASTIC_C4).sin()
    }
}

#[inline]
pub fn out_elastic(t: f32) -> f32 {
    if t == 0.0 {
        0.0
    } else if t == 1.0 {
        1.0
    } else {
        (2.0_f32).powf(-10.0 * t) * ((t * 10.0 - 0.75) * ELASTIC_C4).sin() + 1.0
    }
}

#[inline]
pub fn in_out_elastic(t: f32) -> f32 {
    if t == 0.0 {
        0.0
    } else if t == 1.0 {
        1.0
    } else if t < 0.5 {
        -((2.0_f32).powf(20.0 * t - 10.0) * ((20.0 * t - 11.125) * ELASTIC_C5).sin()) / 2.0
    } else {
        ((2.0_f32).powf(-20.0 * t + 10.0) * ((20.0 * t - 11.125) * ELASTIC_C5).sin()) / 2.0 + 1.0
    }
}

#[inline]
pub fn out_bounce(t: f32) -> f32 {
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
pub fn in_bounce(t: f32) -> f32 {
    1.0 - out_bounce(1.0 - t)
}

#[inline]
pub fn in_out_bounce(t: f32) -> f32 {
    if t < 0.5 {
        (1.0 - out_bounce(1.0 - 2.0 * t)) / 2.0
    } else {
        (1.0 + out_bounce(2.0 * t - 1.0)) / 2.0
    }
}

/// Damped cosine, anchored to f(0) = 0 and f(1) = 1.
///
/// The raw formula `g(t) = 1 - cos(t * π * 4.5) * exp(-t * 6)` satisfies
/// `g(0) = 0` exactly but `g(1) ≠ 1`. We subtract the residual at the
/// endpoints and rescale so the boundary invariants hold.
#[inline]
pub fn spring(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let g = |x: f32| 1.0 - (x * PI * 4.5).cos() * (-x * 6.0).exp();
    let g0 = g(0.0);
    let g1 = g(1.0);
    (g(t) - g0) / (g1 - g0)
}
