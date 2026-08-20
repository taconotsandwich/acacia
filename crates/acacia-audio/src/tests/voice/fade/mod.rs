use super::*;

#[test]
fn fade_in_starts_at_zero() {
    let fade = FadeState::new_fade_in(480);
    assert_eq!(fade.current, 0.0);
    assert!(fade.active);
}

#[test]
fn fade_in_progresses() {
    let mut fade = FadeState::new_fade_in(100);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
    assert!(fade.active);
}

#[test]
fn fade_in_completes() {
    let mut fade = FadeState::new_fade_in(100);
    for _ in 0..101 {
        fade.advance();
    }
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn fade_out_starts_at_one() {
    let fade = FadeState::new_fade_out(480);
    assert_eq!(fade.current, 1.0);
    assert!(fade.active);
}

#[test]
fn fade_out_progresses() {
    let mut fade = FadeState::new_fade_out(100);
    for _ in 0..50 {
        fade.advance();
    }
    assert!((fade.current - 0.5).abs() < 0.02);
}

#[test]
fn fade_out_completes() {
    let mut fade = FadeState::new_fade_out(100);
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
    let fade = FadeState::new_fade_in(0);
    assert_eq!(fade.current, 1.0);
    assert!(fade.is_complete());
}

#[test]
fn zero_duration_fade_out_is_instant() {
    let fade = FadeState::new_fade_out(0);
    assert_eq!(fade.current, 0.0);
    assert!(fade.is_complete());
}
