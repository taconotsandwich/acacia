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
        cancel: None,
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
                canceled: false,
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
    assert!(
        gf.pinches
            .iter()
            .any(|p| p.phase == GesturePhase::Started && p.pointers == [1, 2])
    );

    // The platform cancelling one contact cancels the pinch it was in, and
    // still names the contacts that pinched.
    let mut cancelled = touch(2, [64.0, 10.0], [64.0, 10.0], false, false);
    cancelled.transitions.push(FeedPointerTransition {
        sequence: 1,
        button: FeedPointerButton::Left,
        pressed: false,
        canceled: true,
        sample: sample([64.0, 10.0], 0),
    });
    rec.recognize_gameplay(1, 1.0, &[touch(1, [10.0, 10.0], [10.0, 10.0], true, false), cancelled]);
    let gf = rec.gameplay_frame(1).unwrap();
    assert_eq!(
        gf.pinches.iter().map(|p| (p.phase, p.pointers)).collect::<Vec<_>>(),
        vec![(GesturePhase::Canceled, [1, 2])]
    );
}

/// The same contact, its press cancelled by the platform this step.
fn cancelled_frame(id: u64, pos: [f32; 2]) -> UiInputPointerFrame {
    UiInputPointerFrame {
        up: None,
        cancel: Some(UiPointerButton::Primary),
        away: true,
        ..touch_frame(id, pos, [0.0, 0.0], false, false)
    }
}

#[test]
fn a_cancelled_contact_cancels_its_pan_and_taps_nothing() {
    let env = DummyEnv {
        accepted: true,
        lands: true,
    };
    let mut rec = GestureRecognizer::new();
    rec.recognize_ui(
        3,
        &[touch_frame(1, [20.0, 20.0], [0.0, 0.0], true, true)],
        &[contact(1, 5, [20.0, 20.0], true, true)],
        &env,
    );
    let out = rec.recognize_ui(3, &[cancelled_frame(1, [20.0, 20.0])], &[], &env);
    assert!(
        out.events.is_empty(),
        "a cancelled press is no tap, got {:?}",
        out.events
    );

    rec.recognize_ui(
        3,
        &[touch_frame(2, [50.0, 50.0], [0.0, 0.0], true, true)],
        &[contact(2, 7, [50.0, 50.0], true, true)],
        &env,
    );
    rec.recognize_ui(3, &[touch_frame(2, [70.0, 50.0], [20.0, 0.0], true, false)], &[], &env);
    let out = rec.recognize_ui(3, &[cancelled_frame(2, [70.0, 50.0])], &[], &env);
    assert!(matches!(
        out.events.as_slice(),
        [UiGestureEvent::Pan {
            phase: UiEventPhase::Cancel,
            node: 7,
            ..
        }]
    ));
    assert_eq!(out.panned, UiPanned::Nothing, "a cancelled pan flings nothing");
}

#[test]
fn a_pinch_names_its_contacts_and_ends_cancelled_when_one_is_cancelled() {
    let env = DummyEnv {
        accepted: true,
        lands: true,
    };
    let mut rec = GestureRecognizer::new();
    rec.recognize_ui(
        4,
        &[
            touch_frame(1, [40.0, 40.0], [0.0, 0.0], true, true),
            touch_frame(2, [80.0, 40.0], [0.0, 0.0], true, true),
        ],
        &[
            contact(1, 6, [40.0, 40.0], true, true),
            contact(2, 6, [80.0, 40.0], true, true),
        ],
        &env,
    );
    let out = rec.recognize_ui(
        4,
        &[
            touch_frame(1, [20.0, 40.0], [-20.0, 0.0], true, false),
            touch_frame(2, [100.0, 40.0], [20.0, 0.0], true, false),
        ],
        &[],
        &env,
    );
    let pinch_pointers = [UiPointerId::new(1), UiPointerId::new(2)];
    assert!(out.events.iter().any(|event| matches!(
        event,
        UiGestureEvent::Pinch {
            phase: UiEventPhase::Start,
            pointers,
            ..
        } if *pointers == pinch_pointers
    )));
    let out = rec.recognize_ui(
        4,
        &[
            touch_frame(1, [20.0, 40.0], [0.0, 0.0], true, false),
            cancelled_frame(2, [100.0, 40.0]),
        ],
        &[],
        &env,
    );
    assert!(
        matches!(
            out.events.as_slice(),
            [UiGestureEvent::Pinch {
                phase: UiEventPhase::Cancel,
                node: 6,
                pointers,
                ..
            }] if *pointers == pinch_pointers
        ),
        "got {:?}",
        out.events
    );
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
