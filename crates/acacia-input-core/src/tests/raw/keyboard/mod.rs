use super::*;

fn key(n: u32) -> ControlId {
    ControlId(n)
}

#[test]
fn press_sets_down_and_held() {
    let mut kb = KeyboardState::new();
    kb.press(key(1));
    assert!(kb.is_down(key(1)));
    assert!(kb.is_held(key(1)));
    assert!(!kb.is_up(key(1)));
}

#[test]
fn release_sets_up_and_clears_held() {
    let mut kb = KeyboardState::new();
    kb.press(key(2));
    kb.release(key(2));
    assert!(kb.is_up(key(2)));
    assert!(!kb.is_held(key(2)));
}

#[test]
fn begin_frame_clears_down_and_up() {
    let mut kb = KeyboardState::new();
    kb.press(key(3));
    kb.release(key(3));
    kb.begin_frame();
    assert!(!kb.is_down(key(3)));
    assert!(!kb.is_up(key(3)));
}

#[test]
fn held_persists_across_frames() {
    let mut kb = KeyboardState::new();
    kb.press(key(4));
    kb.begin_frame();
    assert!(kb.is_held(key(4)));
    assert!(!kb.is_down(key(4)));
}

#[test]
fn unknown_key_is_not_down_held_or_up() {
    let kb = KeyboardState::new();
    assert!(!kb.is_down(key(99)));
    assert!(!kb.is_held(key(99)));
    assert!(!kb.is_up(key(99)));
}
