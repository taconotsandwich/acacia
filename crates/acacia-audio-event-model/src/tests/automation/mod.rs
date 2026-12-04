use super::*;
use acacia_audio_mixer::event::automation::Automation;
use acacia_binary::{Value, to_value};
use proptest::prelude::*;

fn curve(points: Vec<(f32, f32)>) -> Automation {
    Automation::new("Speed", AutomationTarget::Volume, points).expect("points are sorted")
}

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn unsorted_points_are_rejected_naming_the_point() {
    let error = Automation::new(
        "Speed",
        AutomationTarget::Volume,
        vec![(0.0, 0.0), (1.0, 1.0), (0.5, 0.5)],
    )
    .unwrap_err();
    let text = invalid_event_text(error);
    assert!(text.contains("points[2].x"), "{text}");
}

#[test]
fn repeated_x_is_rejected() {
    let error = Automation::new("Speed", AutomationTarget::Volume, vec![(0.0, 0.0), (0.0, 1.0)]).unwrap_err();
    assert!(invalid_event_text(error).contains("points[1].x"));
}

#[test]
fn empty_and_non_finite_points_are_rejected() {
    let error = Automation::new("Speed", AutomationTarget::Volume, vec![]).unwrap_err();
    assert!(invalid_event_text(error).contains("points"));

    let error = Automation::new("Speed", AutomationTarget::Volume, vec![(0.0, f32::NAN)]).unwrap_err();
    assert!(invalid_event_text(error).contains("points[0]"));
}

#[test]
fn deserialized_points_are_validated_too() {
    let mut value = to_value(curve(vec![(0.0, 0.0), (1.0, 1.0)])).expect("curve serializes");
    value["points"] = Value::Array(vec![
        Value::Array(vec![Value::from(1.0), Value::from(1.0)]),
        Value::Array(vec![Value::from(0.0), Value::from(0.0)]),
    ]);
    let error = acacia_binary::from_value::<Automation>(value).unwrap_err();
    assert!(error.to_string().contains("points[1].x"), "{error}");
}

#[test]
fn targets_serialize_as_snake_case_variants() {
    let curve = Automation::new(
        "Speed",
        AutomationTarget::EffectParam { slot: 1, index: 2 },
        vec![(0.0, 0.0)],
    )
    .expect("one point is valid");
    let value = to_value(&curve).expect("curve serializes");
    assert_eq!(value["target"]["effect_param"]["slot"], Value::from(1));
    let round_tripped: Automation = acacia_binary::from_value(value).expect("value decodes");
    assert_eq!(round_tripped, curve);

    let value = to_value(self::curve(vec![(0.0, 0.0)])).expect("curve serializes");
    assert_eq!(value["target"], Value::from("volume"));
}

#[test]
fn evaluate_interpolates_linearly_between_points() {
    let curve = curve(vec![(0.0, 0.5), (0.5, 0.8), (1.0, 1.0)]);
    assert!((curve.evaluate(0.25) - 0.65).abs() < 1e-6);
    assert!((curve.evaluate(0.75) - 0.9).abs() < 1e-6);
    assert_eq!(curve.evaluate(-1.0), 0.5);
    assert_eq!(curve.evaluate(2.0), 1.0);
}

#[test]
fn finite_wide_parameter_and_output_ranges_interpolate_without_overflow() {
    let curve = Automation::new(
        "pitch",
        AutomationTarget::Transposition,
        vec![(-f32::MAX, -f32::MAX), (f32::MAX, f32::MAX)],
    )
    .unwrap();
    assert_eq!(curve.evaluate(0.0), 0.0);
    assert_eq!(curve.evaluate(f32::MAX / 2.0), f32::MAX / 2.0);
    assert_eq!(curve.evaluate(-f32::MAX / 2.0), -f32::MAX / 2.0);
}

#[test]
fn event_targets_name_a_slot_a_layer_or_a_send_the_event_can_drive() {
    let single = Instrument::Single {
        clip: "audio://door".into(),
    };
    let layered = Instrument::Layered {
        layers: vec![crate::EventLayer {
            clip: "audio://hum".into(),
            ..Default::default()
        }],
    };
    let level = [(0.0, 0.5)];
    let send = |target: &str| AutomationTarget::SendLevel {
        target_bus: target.into(),
    };
    let accepted = [
        (AutomationTarget::Volume, &single, "SFX"),
        (AutomationTarget::EffectParam { slot: 7, index: 0 }, &single, "SFX"),
        (send("Reverb"), &single, "SFX"),
        (AutomationTarget::LayerVolume { layer: 0 }, &layered, "SFX"),
        (AutomationTarget::LayerPlaybackRate { layer: 0 }, &layered, "SFX"),
    ];
    for (target, instrument, bus) in accepted {
        target
            .validate(instrument, bus, &level)
            .expect("a target the event drives");
    }
    let refused = [
        (
            AutomationTarget::EffectParam { slot: 8, index: 0 },
            &single,
            "SFX",
            "no slot 8",
        ),
        (send("SFX"), &single, "SFX", "cannot send to itself"),
        (send("Reverb"), &single, MASTER_BUS, "has no sends"),
        (
            AutomationTarget::LayerVolume { layer: 1 },
            &layered,
            "SFX",
            "no such layer",
        ),
        (
            AutomationTarget::LayerPlaybackRate { layer: 0 },
            &single,
            "SFX",
            "no such layer",
        ),
        (
            AutomationTarget::BusVolume { bus: "SFX".into() },
            &single,
            "SFX",
            "bus binding table",
        ),
    ];
    for (target, instrument, bus, reason) in refused {
        let text = invalid_event_text(target.validate(instrument, bus, &level).unwrap_err());
        assert!(text.contains(reason), "{text}");
    }
    let text = invalid_event_text(send("Reverb").validate(&single, "SFX", &[(0.0, -0.5)]).unwrap_err());
    assert!(text.contains("send level cannot be negative"), "{text}");
}

/// One to seven points with distinct, sorted, exactly representable x.
fn curve_strategy() -> impl Strategy<Value = Vec<(f32, f32)>> {
    prop::collection::btree_set(-1000i32..1000, 1..8).prop_flat_map(|xs| {
        let xs: Vec<f32> = xs.into_iter().map(|x| x as f32 / 8.0).collect();
        prop::collection::vec(-100.0f32..100.0, xs.len()).prop_map(move |ys| xs.iter().copied().zip(ys).collect())
    })
}

proptest! {
    #[test]
    fn evaluate_stays_within_the_extremes_and_holds_outside(
        points in curve_strategy(),
        x in -2000.0f32..2000.0,
    ) {
        let curve = curve(points.clone());
        let first = points[0];
        let last = points[points.len() - 1];
        let low = points.iter().map(|point| point.1).fold(f32::INFINITY, f32::min);
        let high = points.iter().map(|point| point.1).fold(f32::NEG_INFINITY, f32::max);
        let y = curve.evaluate(x);
        prop_assert!(y >= low && y <= high, "{y} outside [{low}, {high}]");
        if x <= first.0 {
            prop_assert_eq!(y, first.1);
        }
        if x >= last.0 {
            prop_assert_eq!(y, last.1);
        }
    }

    #[test]
    fn evaluate_hits_every_point_exactly(points in curve_strategy()) {
        let curve = curve(points.clone());
        for (x, y) in points {
            prop_assert_eq!(curve.evaluate(x), y);
        }
    }

    #[test]
    fn evaluate_is_monotone_between_consecutive_points(
        points in curve_strategy(),
        t_a in 0.0f32..=1.0,
        t_b in 0.0f32..=1.0,
    ) {
        let curve = curve(points.clone());
        let (t_low, t_high) = if t_a <= t_b { (t_a, t_b) } else { (t_b, t_a) };
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let sample = |t: f32| (x0 + (x1 - x0) * t).min(x1);
            let low = curve.evaluate(sample(t_low));
            let high = curve.evaluate(sample(t_high));
            if y0 <= y1 {
                prop_assert!(low <= high, "rising segment fell: {low} > {high}");
            } else {
                prop_assert!(low >= high, "falling segment rose: {low} < {high}");
            }
        }
    }
}
