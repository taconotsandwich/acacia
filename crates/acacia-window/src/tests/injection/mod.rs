use super::*;
use crate::WindowInputFrames;
use crate::{WindowMouseButton, WindowPointerId, PRIMARY_WINDOW_ID};
use acacia_input::injection::PendingInput;

#[test]
fn same_frame_click_and_key_tap_reach_window_consumers() {
    let mut pending = PendingInput::default();
    pending.queue_pointer([25.0, 40.0]);
    pending.queue_mouse_button("LeftButton", true);
    pending.queue_mouse_button("LeftButton", false);
    pending.queue_mouse_button("Button4", true);
    pending.queue_mouse_button("Button5", true);
    pending.queue_key("Space", true);
    pending.queue_key("Space", false);
    pending.queue_keyboard_text("hello");
    pending.queue_scroll([1.0, 2.0]);
    pending.queue_scroll([-0.5, 3.0]);
    pending.queue_mouse_motion([2.0, -1.0]);
    pending.queue_mouse_motion([0.5, 0.5]);
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    for event in window_events(crate::PRIMARY_WINDOW_ID, pending.events()) {
        frames.ingest(&event);
    }

    let frame = frames.get(PRIMARY_WINDOW_ID).unwrap();
    let pointer = frame.pointer(WindowPointerId::MOUSE).unwrap();
    assert_eq!(pointer.position(), [25.0, 40.0]);
    assert!(pointer.pressed_this_frame(WindowMouseButton::Left));
    assert!(pointer.released_this_frame(WindowMouseButton::Left));
    assert!(!pointer.is_held(WindowMouseButton::Left));
    assert_eq!(frame.key_transitions().len(), 2);
    assert!(frame.key_transitions()[0].pressed);
    assert!(!frame.key_transitions()[1].pressed);
    assert!(!frame.is_key_held("Keyboard/Space"));
    assert_eq!(frame.committed_text(), "hello");
    assert_eq!(frame.wheel(), [0.5, 5.0]);
    assert_eq!(pointer.motion(), [2.5, -0.5]);

    pending.finish_frame();
    frames.begin_frame();
    for event in window_events(crate::PRIMARY_WINDOW_ID, pending.events()) {
        frames.ingest(&event);
    }
    let frame = frames.get(PRIMARY_WINDOW_ID).unwrap();
    assert!(frame.key_transitions().is_empty());
    assert!(frame.committed_text().is_empty());
    assert_eq!(frame.wheel(), [0.0, 0.0]);
    assert_eq!(
        frame.pointer(WindowPointerId::MOUSE).unwrap().motion(),
        [0.0, 0.0]
    );
    assert!(frame
        .pointer(WindowPointerId::MOUSE)
        .unwrap()
        .transitions()
        .is_empty());
    assert_eq!(frame.cursor_position(), Some([25.0, 40.0]));
}
