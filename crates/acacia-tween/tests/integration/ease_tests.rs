//! Easing function boundary and monotonicity tests (see spec 7f §10.1 item 1).

use acacia_tween::Ease;
use proptest::prelude::*;

const EPSILON: f32 = 1e-6;
const MONOTONIC_SLACK: f32 = 1e-5;

/// Variants whose curves intentionally oscillate or overshoot; excluded from
/// monotonicity checks.
const OSCILLATING: &[Ease] = &[
    Ease::InBack,
    Ease::OutBack,
    Ease::InOutBack,
    Ease::InElastic,
    Ease::OutElastic,
    Ease::InOutElastic,
    Ease::InBounce,
    Ease::OutBounce,
    Ease::InOutBounce,
    Ease::Spring,
];

fn is_oscillating(ease: Ease) -> bool {
    OSCILLATING.contains(&ease)
}

#[test]
fn boundary_conditions_at_endpoints() {
    assert_eq!(
        Ease::BUILT_IN_ALL.len(),
        32,
        "BUILT_IN_ALL must list every built-in variant"
    );
    for ease in Ease::BUILT_IN_ALL {
        let v0 = ease.evaluate(0.0);
        let v1 = ease.evaluate(1.0);
        assert!(
            v0.abs() < EPSILON,
            "{:?}: f(0) = {} (expected |f(0)| < {})",
            ease,
            v0,
            EPSILON
        );
        assert!(
            (v1 - 1.0).abs() < EPSILON,
            "{:?}: f(1) = {} (expected |f(1) - 1| < {})",
            ease,
            v1,
            EPSILON
        );
    }
}

#[test]
fn css_keywords_and_built_ins_produce_finite_unit_interval_samples() {
    let samples = [0.0_f32, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    for ease in Ease::BUILT_IN_ALL
        .into_iter()
        .chain([Ease::EASE, Ease::EASE_IN, Ease::EASE_OUT, Ease::EASE_IN_OUT])
    {
        for &t in &samples {
            let v = ease.evaluate(t);
            assert!(v.is_finite(), "{:?} produced non-finite value at {}", ease, t);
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
        for ease in Ease::BUILT_IN_ALL {
            if is_oscillating(ease) {
                continue;
            }
            let a = ease.evaluate(lo);
            let b = ease.evaluate(hi);
            prop_assert!(
                a <= b + MONOTONIC_SLACK,
                "{:?}: f({}) = {} not <= f({}) = {} (+ {} slack)",
                ease,
                lo,
                a,
                hi,
                b,
                MONOTONIC_SLACK
            );
        }
    }
}
