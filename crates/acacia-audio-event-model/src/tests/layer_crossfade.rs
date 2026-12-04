use super::*;

fn range(fade_in: f32, fade_out: f32) -> LayerCrossfade {
    LayerCrossfade {
        parameter: "Speed".into(),
        start: 0.0,
        end: 1.0,
        fade_in,
        fade_out,
        shape: CurveShape::Linear,
    }
}

#[test]
fn both_fades_together_must_fit_inside_the_range() {
    range(0.5, 0.5).validate().expect("the fades meet in the middle");
    let error = range(0.625, 0.625).validate().unwrap_err();
    assert!(error.to_string().contains("fades must fit inside the range"), "{error}");
    let error = range(1.0, 0.125).validate().unwrap_err();
    assert!(error.to_string().contains("fades must fit inside the range"), "{error}");
}

#[test]
fn gain_rises_over_the_fade_in_and_falls_over_the_fade_out() {
    let crossfade = range(0.25, 0.5);
    for (value, gain) in [
        (-0.125, 0.0),
        (0.0, 0.0),
        (0.125, 0.5),
        (0.25, 1.0),
        (0.5, 1.0),
        (0.75, 0.5),
        (0.875, 0.25),
        (1.0, 0.0),
        (1.125, 0.0),
    ] {
        assert_eq!(crossfade.gain(value), gain, "gain at {value}");
    }
}

#[test]
fn a_range_without_fades_sounds_at_full_level_throughout() {
    let crossfade = range(0.0, 0.0);
    assert_eq!(crossfade.gain(0.0), 1.0);
    assert_eq!(crossfade.gain(1.0), 1.0);
    assert_eq!(crossfade.gain(1.5), 0.0);
}
