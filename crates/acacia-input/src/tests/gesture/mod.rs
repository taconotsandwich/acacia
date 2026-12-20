use super::*;
use acacia_input_core::window_feed::{FeedPointerButton, FeedPointerSample, FeedPointerTransition};

struct DummyEnv {
    accepted: bool,
    lands: bool,
}

impl UIGestureEnv for DummyEnv {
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

fn touch_frame(id: u64, pos: [f32; 2], delta: [f32; 2], held: bool, down: bool) -> UIInputPointerFrame {
    UIInputPointerFrame {
        pointer: UIPointerId::new(id),
        pointer_type: UIPointerType::Touch,
        pressure: UIUnitScalar::new(if held { 1.0 } else { 0.0 }).unwrap(),
        position: pos,
        delta,
        ray: None,
        any_held: held,
        down: down.then_some(UIPointerButton::Primary),
        up: (!held && !down).then_some(UIPointerButton::Primary),
        cancel: None,
        buttons: if held {
            UIPointerButtons::PRIMARY
        } else {
            UIPointerButtons::EMPTY
        },
        click_count: 1,
        away: false,
    }
}

fn contact(id: u64, node: u32, pos: [f32; 2], down: bool, held: bool) -> UIGestureContactInput {
    UIGestureContactInput {
        pointer: UIPointerId::new(id),
        pointer_type: UIPointerType::Touch,
        node,
        position: pos,
        buttons: UIPointerButtons::PRIMARY,
        pressure: UIUnitScalar::new(1.0).unwrap(),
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
    assert!(matches!(out.events[0], UIGestureEvent::Tap { node: 5, .. }));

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
        [UIGestureEvent::Pan {
            phase: UIEventPhase::Start,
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
        UIGestureEvent::Pan {
            phase: UIEventPhase::Cancel,
            node: 7,
            ..
        }
    )));
    assert!(out.events.iter().any(|e| matches!(
        e,
        UIGestureEvent::Pinch {
            phase: UIEventPhase::Start,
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
            .any(|p| p.phase == GesturePhase::Started && p.first_pointer == 1 && p.second_pointer == 2)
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
        gf.pinches
            .iter()
            .map(|p| (p.phase, p.first_pointer, p.second_pointer))
            .collect::<Vec<_>>(),
        vec![(GesturePhase::Canceled, 1, 2)]
    );
}

#[test]
fn input_resource_reads_pan_and_pinch_gestures_per_window() {
    let input = crate::InputResource::new();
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

    assert_eq!(input.read_pan_gestures(0, &mut []), 0);
    assert_eq!(input.read_pinch_gestures(0, &mut []), 0);

    {
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(0, 1.0, &[touch(1, [10.0, 10.0], [10.0, 10.0], true, true)]);
        rec.recognize_gameplay(0, 1.0, &[touch(1, [10.0, 10.0], [24.0, 10.0], true, false)]);
    }

    assert_eq!(input.read_pan_gestures(0, &mut []), 1);
    assert_eq!(input.read_pan_gestures(99, &mut []), 0);
    let mut pans = [PanGesture {
        phase: GesturePhase::Canceled,
        pointer: 0,
        position: Vec2::ZERO,
        delta: Vec2::ZERO,
    }; 2];
    let count = input.read_pan_gestures(0, &mut pans);
    assert_eq!(count, 1);
    assert_eq!(pans[0].phase, GesturePhase::Started);
    assert_eq!(pans[0].pointer, 1);
    assert_eq!(pans[0].position, Vec2::new(24.0, 10.0));

    {
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(
            0,
            1.0,
            &[
                touch(1, [24.0, 10.0], [24.0, 10.0], true, false),
                touch(2, [54.0, 10.0], [54.0, 10.0], true, true),
            ],
        );
        rec.recognize_gameplay(
            0,
            1.0,
            &[
                touch(1, [24.0, 10.0], [10.0, 10.0], true, false),
                touch(2, [54.0, 10.0], [68.0, 10.0], true, false),
            ],
        );
    }

    assert_eq!(input.read_pinch_gestures(0, &mut []), 1);
    let mut pinches = [PinchGesture {
        phase: GesturePhase::Canceled,
        first_pointer: 0,
        second_pointer: 0,
        center: Vec2::ZERO,
        scale: 0.0,
        rotation_radians: 0.0,
    }; 1];
    let count = input.read_pinch_gestures(0, &mut pinches);
    assert_eq!(count, 1);
    assert_eq!(pinches[0].phase, GesturePhase::Started);
    assert_eq!(pinches[0].first_pointer, 1);
    assert_eq!(pinches[0].second_pointer, 2);
    assert_eq!(pinches[0].center, Vec2::new(39.0, 10.0));
    assert_eq!(pinches[0].scale, 1.0);
    assert_eq!(pinches[0].rotation_radians, 0.0);
}

/// The same contact, its press cancelled by the platform this step.
fn cancelled_frame(id: u64, pos: [f32; 2]) -> UIInputPointerFrame {
    UIInputPointerFrame {
        up: None,
        cancel: Some(UIPointerButton::Primary),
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
        [UIGestureEvent::Pan {
            phase: UIEventPhase::Cancel,
            node: 7,
            ..
        }]
    ));
    assert_eq!(out.panned, UIPanned::Nothing, "a cancelled pan flings nothing");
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
    let pinch_pointers = [UIPointerId::new(1), UIPointerId::new(2)];
    assert!(out.events.iter().any(|event| matches!(
        event,
        UIGestureEvent::Pinch {
            phase: UIEventPhase::Start,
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
            [UIGestureEvent::Pinch {
                phase: UIEventPhase::Cancel,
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
        [UIGestureEvent::Pan {
            phase: UIEventPhase::Start,
            node: 7,
            ..
        }]
    ));
}
