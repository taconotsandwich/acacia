use super::*;

#[test]
fn fade_in_starts_at_zero() {
    let fade = FadeState::new_fade_in(480, FadeShape::Linear);
    assert_eq!(fade.current, 0.0);
    assert!(fade.active);
}

#[test]
fn fade_in_progresses() {
    let mut fade = FadeState::new_fade_in(100, FadeShape::Linear);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
    assert!(fade.active);
}

#[test]
fn fade_in_completes() {
    let mut fade = FadeState::new_fade_in(100, FadeShape::Linear);
    for _ in 0..101 {
        fade.advance();
    }
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn fade_out_starts_at_one() {
    let fade = FadeState::new_fade_out(480, FadeShape::Linear);
    assert_eq!(fade.current, 1.0);
    assert!(fade.active);
}

#[test]
fn fade_out_progresses() {
    let mut fade = FadeState::new_fade_out(100, FadeShape::Linear);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
}

#[test]
fn fade_out_completes() {
    let mut fade = FadeState::new_fade_out(100, FadeShape::Linear);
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
    let fade = FadeState::new_fade_in(0, FadeShape::Linear);
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn zero_duration_fade_out_is_instant() {
    let fade = FadeState::new_fade_out(0, FadeShape::Linear);
    assert_eq!(fade.current, 0.0);
    assert!(fade.is_complete());
}

#[test]
fn shaped_fades_follow_the_curve_and_finish_on_the_requested_sample() {
    for (shape, quarter) in [
        (FadeShape::Linear, 0.25),
        (FadeShape::EaseIn, 0.0625),
        (FadeShape::EaseOut, 0.4375),
        (FadeShape::SCurve, 0.15625),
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
    let mut fade = FadeState::new_fade_in(100, FadeShape::EaseIn);
    for _ in 0..50 {
        fade.advance();
    }
    assert_eq!(fade.current, 0.25);
    fade = FadeState::new_transition(fade.current, 0.0, 2, FadeShape::Linear);
    assert_eq!(fade.advance(), 0.125);
    assert_eq!(fade.advance(), 0.0);
    assert!(fade.is_complete());
}
