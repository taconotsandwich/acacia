use crate::longhand_id;

use super::*;

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    longhand_id(css_name).expect("test names a canonical longhand")
}

fn white() -> Color {
    Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    }
}

fn black() -> Color {
    Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    }
}

/// A segment moving one longhand from `start` to `end` over a second.
fn segment(css_name: &str, start: AnimatableValue, end: AnimatableValue) -> Segment {
    Segment {
        property: longhand(css_name),
        start,
        end,
        duration_secs: 1.0,
        timing: TimingFunction::Linear,
    }
}

// -- Pacing -------------------------------------------------------------

#[test]
fn linear_easing_identity() {
    assert!((ease(TimingFunction::Linear, 0.0)).abs() < 1e-6);
    assert!((ease(TimingFunction::Linear, 0.5) - 0.5).abs() < 1e-6);
    assert!((ease(TimingFunction::Linear, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn every_timing_function_runs_from_zero_to_one() {
    for timing in [
        TimingFunction::Ease,
        TimingFunction::EaseIn,
        TimingFunction::EaseOut,
        TimingFunction::EaseInOut,
    ] {
        assert!((ease(timing, 0.0)).abs() < 1e-6, "{timing:?} at 0");
        assert!((ease(timing, 1.0) - 1.0).abs() < 1e-6, "{timing:?} at 1");
    }
}

#[test]
fn ease_in_out_midpoint_near_half() {
    // EaseInOut is symmetric, so at t=0.5 the output should be ~0.5
    let mid = ease(TimingFunction::EaseInOut, 0.5);
    assert!((mid - 0.5).abs() < 0.05, "EaseInOut(0.5) = {mid}");
}

#[test]
fn ease_monotonically_increasing() {
    let mut prev = 0.0;
    for i in 1..=100 {
        let t = i as f32 / 100.0;
        let v = ease(TimingFunction::Ease, t);
        assert!(v >= prev - 1e-6, "Ease not monotone at t={t}: {v} < {prev}");
        prev = v;
    }
}

// -- Blending -----------------------------------------------------------

#[test]
fn interpolate_float() {
    let a = AnimatableValue::Float(0.0);
    let b = AnimatableValue::Float(10.0);
    assert_eq!(interpolate(&a, &b, 0.0), AnimatableValue::Float(0.0));
    assert_eq!(interpolate(&a, &b, 0.5), AnimatableValue::Float(5.0));
    assert_eq!(interpolate(&a, &b, 1.0), AnimatableValue::Float(10.0));
}

#[test]
fn interpolate_color() {
    let a = AnimatableValue::Color(black());
    let b = AnimatableValue::Color(white());
    match interpolate(&a, &b, 0.5) {
        AnimatableValue::Color(c) => {
            assert!((c.r - 0.5).abs() < 1e-6);
            assert!((c.g - 0.5).abs() < 1e-6);
            assert!((c.b - 0.5).abs() < 1e-6);
            assert!((c.a - 1.0).abs() < 1e-6);
        }
        other => panic!("expected a colour, got {other:?}"),
    }
}

/// Two kinds cannot be blended, so the destination applies at once.
#[test]
fn mismatched_kinds_take_the_end_value() {
    let a = AnimatableValue::Float(0.0);
    let b = AnimatableValue::Color(white());
    assert_eq!(interpolate(&a, &b, 0.5), b);
}

/// A percentage or `auto` has no pixel value this frame, so it is not
/// something an animation can move.
#[test]
fn a_value_with_no_pixel_form_is_not_animatable() {
    assert_eq!(
        LengthPercentageAuto::Px(4.0).to_animatable(),
        Some(AnimatableValue::Float(4.0))
    );
    assert_eq!(LengthPercentageAuto::Auto.to_animatable(), None);
    assert_eq!(LengthPercentageAuto::Percent(0.5).to_animatable(), None);
    assert_eq!(LengthPercentage::Percent(0.5).to_animatable(), None);
}

// -- Segments -----------------------------------------------------------

#[test]
fn a_segment_runs_from_its_start_to_its_end_and_stops_there() {
    let moving = segment(
        "width",
        AnimatableValue::Float(0.0),
        AnimatableValue::Float(100.0),
    );
    assert_eq!(moving.value_at(0.0), AnimatableValue::Float(0.0));
    assert_eq!(moving.value_at(0.25), AnimatableValue::Float(25.0));
    assert_eq!(moving.value_at(1.0), AnimatableValue::Float(100.0));
    // Past the end it holds the end value rather than overshooting.
    assert_eq!(moving.value_at(9.0), AnimatableValue::Float(100.0));
    assert_eq!(moving.progress(9.0), 1.0);
}

/// A segment with no duration is over the instant it starts, rather than
/// dividing by zero.
#[test]
fn a_segment_with_no_duration_is_already_finished() {
    let mut instant = segment(
        "width",
        AnimatableValue::Float(0.0),
        AnimatableValue::Float(100.0),
    );
    for duration in [0.0, -0.0, -1.0, f32::NEG_INFINITY, f32::NAN] {
        instant.duration_secs = duration;
        assert_eq!(instant.progress(0.0), 1.0, "duration {duration}");
        assert_eq!(instant.value_at(0.0), AnimatableValue::Float(100.0));
    }
}

#[test]
fn a_segment_with_infinite_duration_stays_at_its_start() {
    let mut endless = segment(
        "width",
        AnimatableValue::Float(0.0),
        AnimatableValue::Float(100.0),
    );
    endless.duration_secs = f32::INFINITY;
    assert_eq!(endless.progress(f32::MAX), 0.0);
    assert_eq!(endless.value_at(f32::MAX), AnimatableValue::Float(0.0));
}

#[test]
fn a_segment_is_paced_by_its_own_timing_function() {
    let mut eased = segment(
        "width",
        AnimatableValue::Float(0.0),
        AnimatableValue::Float(100.0),
    );
    eased.timing = TimingFunction::EaseIn;
    let AnimatableValue::Float(value) = eased.value_at(0.5) else {
        panic!("a length segment holds a float");
    };
    assert!(value < 50.0, "ease-in is behind linear at the midpoint");
}

// -- Sampling -----------------------------------------------------------

#[test]
fn sampling_writes_the_value_onto_the_style() {
    let mut style = ComputedStyle::default();
    let moving = segment(
        "width",
        AnimatableValue::Float(0.0),
        AnimatableValue::Float(100.0),
    );

    let sample = sample(&mut style, &moving, 0.5);

    assert_eq!(style.width, LengthPercentageAuto::Px(50.0));
    assert!(
        sample.running,
        "half a second into a second is still moving"
    );
    assert_eq!(sample.composited, Composited::No);
}

/// The cost of a moving value is the cost its own registry row declares.
#[test]
fn a_sampled_value_costs_what_its_row_declares() {
    let mut style = ComputedStyle::default();

    let width = sample(
        &mut style,
        &segment(
            "width",
            AnimatableValue::Float(0.0),
            AnimatableValue::Float(100.0),
        ),
        0.5,
    );
    let row = registry::descriptor(longhand("width")).expect("width has a row");
    assert_eq!(width.damage, row.damage());
    assert!(width.damage.contains(UiDamage::LAYOUT));

    let color = sample(
        &mut style,
        &segment(
            "color",
            AnimatableValue::Color(black()),
            AnimatableValue::Color(white()),
        ),
        0.5,
    );
    assert_eq!(color.damage, UiDamage::PAINT);
}

/// A compositor-promoted property is free while it moves: the compositor
/// scales the layer that was already painted.
#[test]
fn a_promoted_property_costs_nothing_until_it_stops() {
    let mut style = ComputedStyle::default();
    let fade = segment(
        "opacity",
        AnimatableValue::Float(1.0),
        AnimatableValue::Float(0.0),
    );

    let moving = sample(&mut style, &fade, 0.25);
    assert_eq!(moving.damage, UiDamage::NONE);
    assert_eq!(moving.composited, Composited::Multiply(0.75));
    assert!(moving.running);
    assert_eq!(style.opacity, 0.75);

    let stopped = sample(&mut style, &fade, 1.0);
    assert_eq!(stopped.composited, Composited::Done);
    assert!(stopped.damage.contains(UiDamage::PAINT));
    assert!(!stopped.running);
    assert_eq!(style.opacity, 0.0);
}

/// A longhand that does not interpolate has nothing to write, so a segment
/// naming one is over before it starts.
#[test]
fn a_segment_on_a_property_with_no_descriptor_stops_at_once() {
    let mut style = ComputedStyle::default();
    let unknown = Segment {
        property: UiPropertyId::new(60_000),
        start: AnimatableValue::Float(0.0),
        end: AnimatableValue::Float(1.0),
        duration_secs: 1.0,
        timing: TimingFunction::Linear,
    };

    let sample = sample(&mut style, &unknown, 0.0);

    assert!(!sample.running);
    assert_eq!(sample.damage, UiDamage::NONE);
    assert_eq!(sample.composited, Composited::No);
}
