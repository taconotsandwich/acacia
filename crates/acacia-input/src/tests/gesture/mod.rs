use super::*;
use acacia_input_core::window_feed::{FeedPointerButton, FeedPointerSample, FeedPointerTransition};

struct DummyEnv {
    accepted: bool,
    lands: bool,
}

impl UiGestureEnv for DummyEnv {
    fn accepts_input(&self, _node: u32) -> bool {
        self.accepted
    }
    fn common_ancestor(&self, a: u32, _b: u32) -> u32 {
        a
    }
    fn release_lands(&self, _node: u32, _position: [f32; 2]) -> bool {
        self.lands
    }
}

fn touch_frame(id: u64, pos: [f32; 2], delta: [f32; 2], held: bool, down: bool) -> UiInputPointerFrame {
    UiInputPointerFrame {
        pointer: UiPointerId::new(id),
        pointer_type: UiPointerType::Touch,
        pressure: UiUnitScalar::new(if held { 1.0 } else { 0.0 }).unwrap(),
        position: pos,
        delta,
        ray: None,
        any_held: held,
        down: down.then_some(UiPointerButton::Primary),
        up: (!held && !down).then_some(UiPointerButton::Primary),
        buttons: if held {
            UiPointerButtons::PRIMARY
        } else {
            UiPointerButtons::EMPTY
        },
        click_count: 1,
        away: false,
    }
}

fn contact(id: u64, node: u32, pos: [f32; 2], down: bool, held: bool) -> UiGestureContactInput {
    UiGestureContactInput {
        pointer: UiPointerId::new(id),
        pointer_type: UiPointerType::Touch,
        node,
        position: pos,
        buttons: UiPointerButtons::PRIMARY,
        pressure: UiUnitScalar::new(1.0).unwrap(),
        click_count: 1,
        down,
        held,
        disclosure: false,
        spent_by_drag: false,
        can_pan_x: true,
        can_pan_y: true,
        can_pinch: true,
    }
}

#[test]
fn ui_pan_pinch_and_tap_run_through_shared_recognizer() {
    let mut rec = GestureRecognizer::new();
    let env = DummyEnv {
        accepted: true,
        lands: true,
    };

    // Quick tap within slop
    let out = rec.recognize_ui(
        10,
        &[touch_frame(1, [20.0, 20.0], [0.0, 0.0], true, true)],
        &[contact(1, 5, [20.0, 20.0], true, true)],
        &env,
    );
    assert!(out.events.is_empty());
    let out = rec.recognize_ui(10, &[touch_frame(1, [22.0, 20.0], [2.0, 0.0], false, false)], &[], &env);
    assert_eq!(out.events.len(), 1);
    assert!(matches!(out.events[0], UiGestureEvent::Tap { node: 5, .. }));

    // Pan past slop then two-finger pinch cancels pan and opens pinch
    rec.recognize_ui(
        10,
        &[touch_frame(2, [50.0, 50.0], [0.0, 0.0], true, true)],
        &[contact(2, 7, [50.0, 50.0], true, true)],
        &env,
    );
    let out = rec.recognize_ui(10, &[touch_frame(2, [62.0, 50.0], [12.0, 0.0], true, false)], &[], &env);
    assert!(matches!(
        out.events.as_slice(),
        [UiGestureEvent::Pan {
            phase: UiEventPhase::Start,
            node: 7,
            ..
        }]
    ));

    // Add second finger for pinch
    rec.recognize_ui(
        10,
        &[
            touch_frame(2, [62.0, 50.0], [0.0, 0.0], true, false),
            touch_frame(3, [82.0, 50.0], [0.0, 0.0], true, true),
        ],
        &[contact(3, 7, [82.0, 50.0], true, true)],
        &env,
    );
    let out = rec.recognize_ui(
        10,
        &[
            touch_frame(2, [50.0, 50.0], [-12.0, 0.0], true, false),
            touch_frame(3, [94.0, 50.0], [12.0, 0.0], true, false),
        ],
        &[],
        &env,
    );
    assert!(out.events.iter().any(|e| matches!(
        e,
        UiGestureEvent::Pan {
            phase: UiEventPhase::Cancel,
            node: 7,
            ..
        }
    )));
    assert!(out.events.iter().any(|e| matches!(
        e,
        UiGestureEvent::Pinch {
            phase: UiEventPhase::Start,
            node: 7,
            ..
        }
    )));
}

#[test]
fn gameplay_pan_and_pinch_share_the_same_recognizer() {
    let mut rec = GestureRecognizer::new();
    let sample = |pos: [f32; 2], mask: u8| FeedPointerSample {
        position: pos,
        buttons_mask: mask,
        pressure: if mask != 0 { 1.0 } else { 0.0 },
        outside: false,
        ray: None,
    };
    let touch = |id: u64, start: [f32; 2], end: [f32; 2], pressed: bool, down: bool| FeedPointer {
        id,
        kind: FeedPointerKind::Touch,
        frame_start: sample(start, if down { 0 } else { 1 }),
        transitions: if down {
            vec![FeedPointerTransition {
                sequence: 0,
                button: FeedPointerButton::Left,
                pressed: true,
                sample: sample(end, 1),
            }]
        } else {
            Vec::new()
        },
        sample: sample(end, if pressed { 1 } else { 0 }),
        wheels: Vec::new(),
    };

    rec.recognize_gameplay(1, 1.0, &[touch(1, [10.0, 10.0], [10.0, 10.0], true, true)]);
    rec.recognize_gameplay(1, 1.0, &[touch(1, [10.0, 10.0], [22.0, 10.0], true, false)]);
    let gf = rec.gameplay_frame(1).unwrap();
    assert_eq!(gf.pans.len(), 1);
    assert_eq!(gf.pans[0].phase, GesturePhase::Started);

    rec.recognize_gameplay(
        1,
        1.0,
        &[
            touch(1, [22.0, 10.0], [22.0, 10.0], true, false),
            touch(2, [50.0, 10.0], [50.0, 10.0], true, true),
        ],
    );
    rec.recognize_gameplay(
        1,
        1.0,
        &[
            touch(1, [22.0, 10.0], [10.0, 10.0], true, false),
            touch(2, [50.0, 10.0], [64.0, 10.0], true, false),
        ],
    );
    let gf = rec.gameplay_frame(1).unwrap();
    assert!(gf.pinches.iter().any(|p| p.phase == GesturePhase::Started));
}

#[test]
fn ui_pan_starts_only_after_crossing_the_slop_boundary() {
    let mut recognizer = GestureRecognizer::new();
    let env = DummyEnv {
        accepted: true,
        lands: true,
    };
    recognizer.recognize_ui(
        1,
        &[touch_frame(1, [0.0, 0.0], [0.0, 0.0], true, true)],
        &[contact(1, 7, [0.0, 0.0], true, true)],
        &env,
    );
    let boundary = recognizer.recognize_ui(
        1,
        &[touch_frame(1, [PAN_SLOP, 0.0], [PAN_SLOP, 0.0], true, false)],
        &[],
        &env,
    );
    assert!(boundary.events.is_empty());
    let crossed = recognizer.recognize_ui(
        1,
        &[touch_frame(1, [PAN_SLOP + 1.0, 0.0], [1.0, 0.0], true, false)],
        &[],
        &env,
    );
    assert!(matches!(
        crossed.events.as_slice(),
        [UiGestureEvent::Pan {
            phase: UiEventPhase::Start,
            node: 7,
            ..
        }]
    ));
}
