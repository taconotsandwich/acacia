//! Easing function boundary and monotonicity tests (see spec 7f §10.1 item 1).

use acacia_tween::ease::EaseKind;
use proptest::prelude::*;

const EPSILON: f32 = 1e-6;
const MONOTONIC_SLACK: f32 = 1e-5;

/// Variants whose curves intentionally oscillate or overshoot; excluded from
/// monotonicity checks.
const OSCILLATING: &[EaseKind] = &[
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

fn is_oscillating(kind: EaseKind) -> bool {
    OSCILLATING.contains(&kind)
}

#[test]
fn boundary_conditions_at_endpoints() {
    assert_eq!(EaseKind::ALL.len(), 26, "ALL must list every variant");
    for kind in EaseKind::ALL {
        let f = kind.func();
        let v0 = f(0.0);
        let v1 = f(1.0);
        assert!(
            v0.abs() < EPSILON,
            "{:?}: f(0) = {} (expected |f(0)| < {})",
            kind,
            v0,
            EPSILON
        );
        assert!(
            (v1 - 1.0).abs() < EPSILON,
            "{:?}: f(1) = {} (expected |f(1) - 1| < {})",
            kind,
            v1,
            EPSILON
        );
    }
}

#[test]
fn dispatch_matches_free_functions() {
    // Sanity check: the function pointer returned by `func()` produces the same
    // value as the corresponding free function at a sampling of t values.
    let samples = [0.0_f32, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    for kind in EaseKind::ALL {
        let f = kind.func();
        for &t in &samples {
            let via_dispatch = f(t);
            let via_free = match kind {
                EaseKind::Linear => acacia_tween::ease::linear(t),
                EaseKind::InSine => acacia_tween::ease::in_sine(t),
                EaseKind::OutSine => acacia_tween::ease::out_sine(t),
                EaseKind::InOutSine => acacia_tween::ease::in_out_sine(t),
                EaseKind::InQuad => acacia_tween::ease::in_quad(t),
                EaseKind::OutQuad => acacia_tween::ease::out_quad(t),
                EaseKind::InOutQuad => acacia_tween::ease::in_out_quad(t),
                EaseKind::InCubic => acacia_tween::ease::in_cubic(t),
                EaseKind::OutCubic => acacia_tween::ease::out_cubic(t),
                EaseKind::InOutCubic => acacia_tween::ease::in_out_cubic(t),
                EaseKind::InQuart => acacia_tween::ease::in_quart(t),
                EaseKind::OutQuart => acacia_tween::ease::out_quart(t),
                EaseKind::InOutQuart => acacia_tween::ease::in_out_quart(t),
                EaseKind::InExpo => acacia_tween::ease::in_expo(t),
                EaseKind::OutExpo => acacia_tween::ease::out_expo(t),
                EaseKind::InOutExpo => acacia_tween::ease::in_out_expo(t),
                EaseKind::InBack => acacia_tween::ease::in_back(t),
                EaseKind::OutBack => acacia_tween::ease::out_back(t),
                EaseKind::InOutBack => acacia_tween::ease::in_out_back(t),
                EaseKind::InElastic => acacia_tween::ease::in_elastic(t),
                EaseKind::OutElastic => acacia_tween::ease::out_elastic(t),
                EaseKind::InOutElastic => acacia_tween::ease::in_out_elastic(t),
                EaseKind::InBounce => acacia_tween::ease::in_bounce(t),
                EaseKind::OutBounce => acacia_tween::ease::out_bounce(t),
                EaseKind::InOutBounce => acacia_tween::ease::in_out_bounce(t),
                EaseKind::Spring => acacia_tween::ease::spring(t),
            };
            assert_eq!(
                via_dispatch.to_bits(),
                via_free.to_bits(),
                "{:?} at t={}: dispatch {} vs free {}",
                kind,
                t,
                via_dispatch,
                via_free
            );
        }
    }
}

proptest! {
    #[test]
    fn non_oscillating_is_monotonic_non_decreasing(
        t1 in 0.0_f32..=1.0,
        t2 in 0.0_f32..=1.0,
    ) {
        prop_assume!(t1.is_finite() && t2.is_finite());
        let (lo, hi) = if t1 < t2 { (t1, t2) } else { (t2, t1) };
        for kind in EaseKind::ALL {
            if is_oscillating(kind) {
                continue;
            }
            let f = kind.func();
            let a = f(lo);
            let b = f(hi);
            prop_assert!(
                a <= b + MONOTONIC_SLACK,
                "{:?}: f({}) = {} not <= f({}) = {} (+ {} slack)",
                kind,
                lo,
                a,
                hi,
                b,
                MONOTONIC_SLACK
            );
        }
    }
}
