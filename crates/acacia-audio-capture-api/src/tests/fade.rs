use super::*;
use acacia_audio_effects::CurveShape;

#[test]
fn fade_snapshots_resume_every_shape_at_partial_complete_and_overshot_positions() {
    for shape in [
        CurveShape::Linear,
        CurveShape::EaseIn,
        CurveShape::EaseOut,
        CurveShape::SCurve,
    ] {
        for duration in [0, 1, 137] {
            for elapsed in [0, 1, 53, 137, 191] {
                let mut original = FadeState::new_transition(0.13, 0.91, duration, shape);
                original.advance_frames(elapsed);
                let recorded = RecordedFade::capture(&original).unwrap();
                let encoded = serde_json::to_vec(&recorded).unwrap();
                let recorded: RecordedFade = serde_json::from_slice(&encoded).unwrap();
                recorded.validate().unwrap();
                let mut restored = recorded.prepare();
                for frames in [0, 1, 31, 19, 137] {
                    assert_eq!(original.advance_frames(frames), restored.advance_frames(frames));
                    assert_eq!(original.remaining_samples(), restored.remaining_samples());
                }
            }
        }
    }
}

#[test]
fn fade_in_starts_at_zero() {
    let fade = FadeState::new_fade_in(480, CurveShape::Linear);
    assert_eq!(fade.current, 0.0);
    assert!(fade.active);
}

#[test]
fn fade_in_progresses() {
    let mut fade = FadeState::new_fade_in(100, CurveShape::Linear);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
    assert!(fade.active);
}

#[test]
fn fade_in_completes() {
    let mut fade = FadeState::new_fade_in(100, CurveShape::Linear);
    for _ in 0..101 {
        fade.advance();
    }
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn fade_out_starts_at_one() {
    let fade = FadeState::new_fade_out(480, CurveShape::Linear);
    assert_eq!(fade.current, 1.0);
    assert!(fade.active);
}

#[test]
fn fade_out_progresses() {
    let mut fade = FadeState::new_fade_out(100, CurveShape::Linear);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
}

#[test]
fn fade_out_completes() {
    let mut fade = FadeState::new_fade_out(100, CurveShape::Linear);
    for _ in 0..101 {
        fade.advance();
    }
    assert_eq!(fade.current, 0.0);
    assert!(fade.is_complete());
}

#[test]
fn instant_fade_is_complete() {
    let fade = FadeState::new_instant(0.75);
    assert_eq!(fade.current, 0.75);
    assert!(fade.is_complete());
}

#[test]
fn instant_fade_advance_is_stable() {
    let mut fade = FadeState::new_instant(1.0);
    let val = fade.advance();
    assert_eq!(val, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn zero_duration_fade_in_is_instant() {
    let fade = FadeState::new_fade_in(0, CurveShape::Linear);
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn zero_duration_fade_out_is_instant() {
    let fade = FadeState::new_fade_out(0, CurveShape::Linear);
    assert_eq!(fade.current, 0.0);
    assert!(fade.is_complete());
}

#[test]
fn shaped_fades_follow_the_curve_and_finish_on_the_requested_sample() {
    for (shape, quarter) in [
        (CurveShape::Linear, 0.25),
        (CurveShape::EaseIn, 0.0625),
        (CurveShape::EaseOut, 0.4375),
        (CurveShape::SCurve, 0.15625),
    ] {
        let mut fade = FadeState::new_fade_in(4, shape);
        assert_eq!(fade.advance(), quarter);
        fade.advance();
        fade.advance();
        assert!(fade.active);
        assert_eq!(fade.advance(), 1.0);
        assert!(fade.is_complete());
        assert_eq!(fade.advance(), 1.0);
        let mut falling = FadeState::new_transition(0.8, 0.2, 4, shape);
        assert!((falling.advance() - (0.8 - 0.6 * quarter)).abs() < 1e-6);
    }
}

#[test]
fn interrupting_a_fade_continues_from_its_current_gain() {
    let mut fade = FadeState::new_fade_in(100, CurveShape::EaseIn);
    for _ in 0..50 {
        fade.advance();
    }
    assert_eq!(fade.current, 0.25);
    fade = FadeState::new_transition(fade.current, 0.0, 2, CurveShape::Linear);
    assert_eq!(fade.advance(), 0.125);
    assert_eq!(fade.advance(), 0.0);
    assert!(fade.is_complete());
}

#[test]
fn fades_report_their_duration_elapsed_samples_and_progress() {
    let mut fade = FadeState::new_fade_in(480, CurveShape::EaseIn);
    assert_eq!(fade.duration_samples(), 480);
    assert_eq!(fade.elapsed_samples(), 0);
    assert_eq!(fade.progress(), 0.0);
    assert_eq!(fade.remaining_samples(), 480);
    fade.advance_frames(120);
    assert_eq!(fade.elapsed_samples(), 120);
    assert_eq!(fade.progress(), 0.25);
    assert_eq!(fade.remaining_samples(), 360);
    fade.advance_frames(1000);
    assert_eq!(fade.duration_samples(), 480);
    assert_eq!(fade.elapsed_samples(), 480);
    assert_eq!(fade.progress(), 1.0);
    assert_eq!(fade.remaining_samples(), 0);
    let instant = FadeState::new_instant(0.3);
    assert_eq!(instant.duration_samples(), 0);
    assert_eq!(instant.progress(), 1.0);
    let unchanged = FadeState::new_transition(0.4, 0.4, 64, CurveShape::Linear);
    assert_eq!(unchanged.duration_samples(), 64);
    assert_eq!(unchanged.progress(), 1.0);
}

#[test]
fn recorded_fades_refuse_non_finite_levels_and_finished_active_cursors() {
    let fade = RecordedFade::capture(&FadeState::new_fade_in(8, CurveShape::Linear)).unwrap();
    fade.validate().unwrap();
    for invalid in [
        RecordedFade {
            current: f32::NAN,
            ..fade
        },
        RecordedFade {
            target: f32::INFINITY,
            ..fade
        },
        RecordedFade {
            start: f32::NEG_INFINITY,
            ..fade
        },
        RecordedFade { elapsed: 8, ..fade },
    ] {
        assert!(invalid.validate().is_err(), "{invalid:?}");
    }
    RecordedFade {
        elapsed: 8,
        active: false,
        ..fade
    }
    .validate()
    .unwrap();
    let mut broken = FadeState::new_fade_in(8, CurveShape::Linear);
    broken.target = f32::NAN;
    assert!(RecordedFade::capture(&broken).is_none());
}
