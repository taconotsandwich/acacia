use super::*;

fn btn(n: u32) -> ControlId {
    ControlId(n)
}

#[test]
fn press_sets_down_and_held() {
    let mut m = MouseState::new();
    m.press(btn(0));
    assert!(m.is_down(btn(0)));
    assert!(m.is_held(btn(0)));
    assert!(!m.is_up(btn(0)));
}

#[test]
fn release_sets_up_and_clears_held() {
    let mut m = MouseState::new();
    m.press(btn(1));
    m.release(btn(1));
    assert!(m.is_up(btn(1)));
    assert!(!m.is_held(btn(1)));
}

#[test]
fn begin_frame_clears_down_up_delta_scroll() {
    let mut m = MouseState::new();
    m.press(btn(0));
    m.release(btn(0));
    m.delta = [5.0, 3.0];
    m.scroll_delta = [0.0, 2.0];
    m.begin_frame();
    assert!(!m.is_down(btn(0)));
    assert!(!m.is_up(btn(0)));
    assert_eq!(m.delta, [0.0, 0.0]);
    assert_eq!(m.scroll_delta, [0.0, 0.0]);
}

#[test]
fn held_persists_across_frames() {
    let mut m = MouseState::new();
    m.press(btn(2));
    m.begin_frame();
    assert!(m.is_held(btn(2)));
    assert!(!m.is_down(btn(2)));
}

#[test]
fn position_survives_begin_frame() {
    let mut m = MouseState::new();
    m.position = [100.0, 200.0];
    m.begin_frame();
    assert_eq!(m.position, [100.0, 200.0]);
}

#[test]
fn defaults_visible_not_locked() {
    let m = MouseState::new();
    assert!(m.visible);
    assert!(!m.locked);
}
