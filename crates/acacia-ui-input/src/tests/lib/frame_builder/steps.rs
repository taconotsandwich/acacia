use acacia_input::engine::InputState;
use acacia_input_core::window_feed::{
    FeedComposition, FeedDoubleClick, FeedKeyModifiers, FeedKeyPress, FeedPointer, FeedPointerButton, FeedPointerKind,
    FeedPointerSample, FeedPointerTransition, FeedTextEvent, FeedWheel, FeedWheelPhase, FeedWheelUnit, WindowFeedFrame,
    WindowFramesFeed,
};
use acacia_ui_api::input::{UIActionModifiers, UIPointerButton, UIWheelDeltaMode};
use acacia_ui_api::navigation::UIFocusDirection;

use crate::frame_builder::{build_frames_with_input, build_key_steps};
use crate::input_types::{UIInputClipboardIntent, UIInputHistoryStep, UIInputKeyStep};

#[derive(Default)]
struct FeedBuilder {
    modifiers: FeedKeyModifiers,
    presses: Vec<FeedKeyPress>,
    texts: Vec<FeedTextEvent>,
    text_seqs: Vec<usize>,
    next_seq: usize,
}

impl FeedBuilder {
    fn key(&mut self, name: &str, pressed: bool) {
        match name {
            "ShiftLeft" | "ShiftRight" => self.modifiers.shift = pressed,
            "ControlLeft" | "ControlRight" => self.modifiers.control = pressed,
            "AltLeft" | "AltRight" => self.modifiers.alt = pressed,
            "MetaLeft" | "MetaRight" => self.modifiers.meta = pressed,
            _ => {}
        }
        if pressed {
            self.presses.push(FeedKeyPress {
                control_path: format!("Keyboard/{name}"),
                modifiers: self.modifiers,
                text_before: self.texts.len(),
                key_sequence: self.presses.len(),
                pointer_sequence: self.next_seq,
                repeat: false,
            });
            self.next_seq += 1;
        }
    }

    fn text(&mut self, text: &str) {
        self.texts.push(FeedTextEvent::Committed(text.to_owned()));
        self.text_seqs.push(self.next_seq);
    }

    fn finish(self) -> WindowFeedFrame {
        WindowFeedFrame {
            window: 2,
            scale_factor: 1.0,
            focused: true,
            focus_lost: false,
            keyboard_modifiers: self.modifiers,
            current_modifiers: self.modifiers,
            key_transitions: Vec::new(),
            key_presses: self.presses,
            text_events: self.texts,
            text_pointer_sequences: self.text_seqs,
            composition: FeedComposition::default(),
            pointers: Vec::new(),
        }
    }
}

fn only_step(win: &WindowFeedFrame, macos: bool) -> UIInputKeyStep {
    let mut steps = build_key_steps(win, macos, None);
    assert_eq!(steps.len(), 1, "one press is one step");
    steps.remove(0)
}

fn keys(names: &[&str], macos: bool) -> UIInputKeyStep {
    let mut b = FeedBuilder::default();
    for name in names {
        b.key(name, true);
    }
    only_step(&b.finish(), macos)
}

fn click_feed(pos: [f32; 2], pressed: bool) -> WindowFramesFeed {
    let mut feed = WindowFramesFeed::default();
    feed.windows.push(WindowFeedFrame {
        window: 0,
        scale_factor: 1.0,
        focused: true,
        focus_lost: false,
        keyboard_modifiers: FeedKeyModifiers::default(),
        current_modifiers: FeedKeyModifiers::default(),
        key_transitions: Vec::new(),
        key_presses: Vec::new(),
        text_events: Vec::new(),
        text_pointer_sequences: Vec::new(),
        composition: FeedComposition::default(),
        pointers: vec![FeedPointer {
            id: 0,
            kind: FeedPointerKind::Mouse,
            frame_start: FeedPointerSample {
                position: pos,
                buttons_mask: if pressed { 0 } else { 1 },
                ..Default::default()
            },
            transitions: vec![FeedPointerTransition {
                sequence: 0,
                button: FeedPointerButton::Left,
                pressed,
                canceled: false,
                sample: FeedPointerSample {
                    position: pos,
                    buttons_mask: if pressed { 1 } else { 0 },
                    ..Default::default()
                },
            }],
            sample: FeedPointerSample {
                position: pos,
                buttons_mask: if pressed { 1 } else { 0 },
                ..Default::default()
            },
            wheels: Vec::new(),
        }],
    });
    feed
}

#[test]
fn released_chords_keep_press_time_modifiers_without_claiming_later_plain_keys() {
    for (macos, modifier) in [(false, "ControlLeft"), (true, "MetaLeft")] {
        for letter in ["KeyA", "KeyC", "KeyZ"] {
            let mut b = FeedBuilder::default();
            for (name, pressed) in [(modifier, true), (letter, true), (letter, false), (modifier, false)] {
                b.key(name, pressed);
            }
            b.key(letter, true);
            b.key(letter, false);
            let win = b.finish();
            let steps = build_key_steps(&win, macos, None);
            assert_eq!(steps.len(), 2, "each press is its own step");
            match letter {
                "KeyA" => assert!(steps[0].select_all),
                "KeyZ" => assert_eq!(steps[0].history, Some(UIInputHistoryStep::Back)),
                _ => assert!(steps[0].clipboard.is_some()),
            }
            let plain = &steps[1];
            assert!(!plain.select_all && plain.clipboard.is_none() && plain.history.is_none());
        }
    }

    let mut b = FeedBuilder::default();
    for (name, pressed) in [("ShiftLeft", true), ("Tab", true), ("Tab", false), ("ShiftLeft", false)] {
        b.key(name, pressed);
    }
    assert_eq!(
        only_step(&b.finish(), true).navigation,
        Some(UIFocusDirection::Previous)
    );
}

#[test]
fn each_press_is_its_own_step_after_the_text_that_came_before_it() {
    let mut b = FeedBuilder::default();
    b.text("a");
    b.key("KeyA", true);
    b.key("KeyA", false);
    b.key("ArrowLeft", true);
    b.key("ArrowLeft", false);
    b.key("ShiftLeft", true);
    b.key("ArrowLeft", true);
    b.text("b");
    let steps = build_key_steps(&b.finish(), false, None);
    let read: Vec<_> = steps
        .iter()
        .map(|step| {
            (
                step.key_event.as_ref().map(|ev| ev.key.as_str()),
                step.text_events.len(),
                step.edit_keys.left,
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (Some("KeyA"), 1, false),
            (Some("ArrowLeft"), 0, true),
            (Some("ArrowLeft"), 0, true),
            (None, 1, false),
        ],
    );
    assert!(!steps[1].edit_keys.extend && steps[2].edit_keys.extend);
    assert_eq!(steps[2].modifiers, UIActionModifiers::SHIFT);
    assert_eq!(build_key_steps(&FeedBuilder::default().finish(), false, None).len(), 1);
}

#[test]
fn platform_editing_accelerators_use_command_on_macos_and_control_elsewhere() {
    for (macos, accelerator, other) in [(true, "MetaLeft", "ControlLeft"), (false, "ControlLeft", "MetaLeft")] {
        for (key, intent) in [
            ("KeyC", UIInputClipboardIntent::Copy),
            ("KeyX", UIInputClipboardIntent::Cut),
            ("KeyV", UIInputClipboardIntent::Paste),
        ] {
            assert_eq!(keys(&[accelerator, key], macos).clipboard, Some(intent));
            assert_eq!(keys(&[other, key], macos).clipboard, None);
        }
        assert!(keys(&[accelerator, "KeyA"], macos).select_all);
        assert!(!keys(&[other, "KeyA"], macos).select_all);
        assert_eq!(
            keys(&[accelerator, "KeyZ"], macos).history,
            Some(UIInputHistoryStep::Back)
        );
        assert_eq!(
            keys(&[accelerator, "ShiftLeft", "KeyZ"], macos).history,
            Some(UIInputHistoryStep::Forward)
        );
        assert_eq!(keys(&[other, "KeyZ"], macos).history, None);
    }
}

#[test]
fn word_navigation_uses_option_on_macos_and_control_elsewhere() {
    for (macos, modifier, other) in [(true, "AltLeft", "ControlLeft"), (false, "ControlLeft", "AltLeft")] {
        let frame = keys(&[modifier, "ShiftLeft", "ArrowLeft"], macos);
        assert!(frame.edit_keys.word && frame.edit_keys.extend && frame.edit_keys.left);
        assert!(!keys(&[other, "ArrowLeft"], macos).edit_keys.word);
    }
}

#[test]
fn super_modifiers_preserve_meta_without_becoming_shortcut_keys() {
    for name in ["MetaLeft", "MetaRight"] {
        let frame = keys(&[name, "KeyS"], false);
        assert!(frame.modifiers.contains(UIActionModifiers::META));
        assert!(!frame.modifiers.contains(UIActionModifiers::CONTROL));
        let event = frame.key_event.as_ref().expect("KeyS event");
        assert_eq!(event.key, "KeyS");
        assert!(event.modifiers.contains(UIActionModifiers::META));
    }
}

#[test]
fn later_modifiers_do_not_turn_an_earlier_letter_into_an_accelerator() {
    let mut b = FeedBuilder::default();
    b.key("KeyA", true);
    b.key("ControlLeft", true);
    let frame = only_step(&b.finish(), false);
    assert!(!frame.select_all);
    assert_eq!(frame.key_event.as_ref().unwrap().modifiers, UIActionModifiers::EMPTY);
}

#[test]
fn the_context_menu_key_or_shift_f10_alone_asks_for_a_context_menu() {
    for macos in [false, true] {
        assert!(keys(&["ContextMenu"], macos).context_menu);
        assert!(keys(&["ShiftLeft", "F10"], macos).context_menu);
        assert!(!keys(&["F10"], macos).context_menu, "F10 alone opens the menu bar");
        assert!(!keys(&["ShiftLeft", "ContextMenu"], macos).context_menu);
        for modifier in ["ControlLeft", "AltLeft", "MetaLeft"] {
            assert!(!keys(&["ShiftLeft", modifier, "F10"], macos).context_menu);
            assert!(!keys(&[modifier, "ContextMenu"], macos).context_menu);
        }
        assert!(!keys(&["KeyM"], macos).context_menu);
    }
}

#[test]
fn frame_builder_populates_multi_tap_click_count_within_delay_and_slop() {
    let mut input = InputState::new();

    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], true)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 1);
    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], false)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 1);

    input.poll_tick(0.15).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([22.0, 21.0], true)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 2);
    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([22.0, 21.0], false)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 2);

    input.poll_tick(0.75).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([22.0, 21.0], true)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 1);
}

#[test]
fn a_cancelled_press_reports_cancel_not_up_and_breaks_the_click_streak() {
    let cancel_feed = |pos| {
        let mut feed = click_feed(pos, false);
        feed.windows[0].pointers[0].transitions[0].canceled = true;
        feed
    };
    let mut input = InputState::new();
    input.poll_tick(0.05).unwrap();
    build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], true)));
    input.poll_tick(0.05).unwrap();
    build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], false)));

    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], true)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 2);
    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&cancel_feed([20.0, 20.0])));
    let edge = frames[0].pointer_steps[0].all[0];
    assert_eq!(edge.cancel, Some(UIPointerButton::Primary));
    assert_eq!(edge.up, None, "a cancelled press never comes up");
    assert_eq!(edge.click_count, 1);
    let last = frames[0].pointer_steps.last().unwrap().all[0];
    assert_eq!(last.cancel, None, "the cancel belongs to its edge alone");

    input.poll_tick(0.05).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&click_feed([20.0, 20.0], true)));
    assert_eq!(
        frames[0].pointer_steps[0].all[0].click_count, 1,
        "a cancelled press chains into no multi-click"
    );
}

#[test]
fn a_wheel_report_keeps_its_unit_and_its_own_count() {
    let mut input = InputState::new();
    let mut feed = WindowFramesFeed::default();
    let mut frame = FeedBuilder::default().finish();
    frame.scale_factor = 2.0;
    frame.pointers.push(FeedPointer {
        id: 0,
        kind: FeedPointerKind::Mouse,
        frame_start: FeedPointerSample::default(),
        transitions: Vec::new(),
        sample: FeedPointerSample::default(),
        wheels: vec![
            FeedWheel {
                unit: FeedWheelUnit::Lines,
                phase: FeedWheelPhase::Moved,
                delta: [0.0, -2.0],
            },
            FeedWheel {
                unit: FeedWheelUnit::Pixels,
                phase: FeedWheelPhase::Moved,
                delta: [8.0, 4.0],
            },
        ],
    });
    feed.windows.push(frame);
    let frames = build_frames_with_input(&mut input, Some(&feed));

    let wheels = &frames[0].pointer_steps.last().unwrap().wheels;
    assert_eq!(wheels.len(), 2);
    assert_eq!(wheels[0].delta_mode, UIWheelDeltaMode::Line);
    assert_eq!(wheels[0].raw_delta, [0.0, -2.0], "a line report counts lines");
    assert_eq!(wheels[0].travel, [0.0, -120.0]);
    assert_eq!(wheels[1].delta_mode, UIWheelDeltaMode::Pixel);
    assert_eq!(
        wheels[1].raw_delta,
        [4.0, 2.0],
        "a pixel report counts the window's logical pixels"
    );
    assert_eq!(wheels[1].travel, [4.0, 2.0]);
}

#[test]
fn the_window_feed_carries_the_platform_click_limits() {
    let mut input = InputState::new();
    let slow = |pos, pressed| WindowFramesFeed {
        double_click: FeedDoubleClick {
            interval_secs: 0.9,
            slop_logical: 5.0,
        },
        ..click_feed(pos, pressed)
    };
    input.poll_tick(0.05).unwrap();
    build_frames_with_input(&mut input, Some(&slow([20.0, 20.0], true)));
    input.poll_tick(0.05).unwrap();
    build_frames_with_input(&mut input, Some(&slow([20.0, 20.0], false)));
    input.poll_tick(0.8).unwrap();
    let frames = build_frames_with_input(&mut input, Some(&slow([20.0, 20.0], true)));
    assert_eq!(frames[0].pointer_steps[0].all[0].click_count, 2);
}

#[test]
fn pointer_edges_use_logical_positions_and_displacements() {
    let mut frame = FeedBuilder::default().finish();
    frame.scale_factor = 2.0;
    let end = FeedPointerSample {
        position: [10.0, 14.0],
        buttons_mask: 1,
        ..Default::default()
    };
    frame.pointers.push(FeedPointer {
        id: 1,
        kind: FeedPointerKind::Mouse,
        frame_start: FeedPointerSample {
            position: [4.0, 8.0],
            ..Default::default()
        },
        transitions: vec![FeedPointerTransition {
            sequence: 0,
            button: FeedPointerButton::Left,
            pressed: true,
            canceled: false,
            sample: end,
        }],
        sample: end,
        wheels: Vec::new(),
    });
    let mut feed = WindowFramesFeed::default();
    feed.windows.push(frame);
    let mut input = InputState::new();
    let frames = build_frames_with_input(&mut input, Some(&feed));
    let window = &frames[0];
    assert_eq!(window.start.all[0].position, [2.0, 4.0]);
    let edge = &window.pointer_steps[0].all[0];
    assert_eq!(edge.position, [5.0, 7.0]);
    assert_eq!(edge.delta, [3.0, 3.0]);
}
