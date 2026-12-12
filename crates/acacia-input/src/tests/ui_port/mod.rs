use acacia_input_core::window_feed::{FeedComposition, FeedKeyModifiers, FeedKeyPress, FeedTextEvent, WindowFeedFrame};
use acacia_ui_api::input::UiActionModifiers;
use acacia_ui_api::input_port::{UiInputClipboardIntent, UiInputHistoryStep, UiInputKeyStep};
use acacia_ui_api::navigation::UiFocusDirection;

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
                pointer_sequence: self.next_seq,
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

fn only_step(win: &WindowFeedFrame, macos: bool) -> UiInputKeyStep {
    let mut steps = super::build_key_steps_raw_for_test(win, macos);
    assert_eq!(steps.len(), 1, "one press is one step");
    steps.remove(0)
}

fn keys(names: &[&str], macos: bool) -> UiInputKeyStep {
    let mut b = FeedBuilder::default();
    for name in names {
        b.key(name, true);
    }
    only_step(&b.finish(), macos)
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
            let steps = super::build_key_steps_raw_for_test(&win, macos);
            assert_eq!(steps.len(), 2, "each press is its own step");
            match letter {
                "KeyA" => assert!(steps[0].select_all),
                "KeyZ" => assert_eq!(steps[0].history, Some(UiInputHistoryStep::Back)),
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
        Some(UiFocusDirection::Previous)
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
    let steps = super::build_key_steps_raw_for_test(&b.finish(), false);
    let read: Vec<_> = steps
        .iter()
        .map(|step| {
            (
                step.pressed_keys
                    .iter()
                    .map(|press| press.key.as_str())
                    .collect::<Vec<_>>(),
                step.text_events.len(),
                step.edit_keys.left,
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (vec!["KeyA"], 1, false),
            (vec!["ArrowLeft"], 0, true),
            (vec!["ArrowLeft"], 0, true),
            (Vec::new(), 1, false),
        ],
    );
    assert!(!steps[1].edit_keys.extend && steps[2].edit_keys.extend);
    assert_eq!(steps[2].modifiers, UiActionModifiers::SHIFT);
    assert_eq!(
        super::build_key_steps_raw_for_test(&FeedBuilder::default().finish(), false).len(),
        1,
    );
}

#[test]
fn platform_editing_accelerators_use_command_on_macos_and_control_elsewhere() {
    for (macos, accelerator, other) in [(true, "MetaLeft", "ControlLeft"), (false, "ControlLeft", "MetaLeft")] {
        for (key, intent) in [
            ("KeyC", UiInputClipboardIntent::Copy),
            ("KeyX", UiInputClipboardIntent::Cut),
            ("KeyV", UiInputClipboardIntent::Paste),
        ] {
            assert_eq!(keys(&[accelerator, key], macos).clipboard, Some(intent));
            assert_eq!(keys(&[other, key], macos).clipboard, None);
        }
        assert!(keys(&[accelerator, "KeyA"], macos).select_all);
        assert!(!keys(&[other, "KeyA"], macos).select_all);
        assert_eq!(
            keys(&[accelerator, "KeyZ"], macos).history,
            Some(UiInputHistoryStep::Back)
        );
        assert_eq!(
            keys(&[accelerator, "ShiftLeft", "KeyZ"], macos).history,
            Some(UiInputHistoryStep::Forward)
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
        assert!(frame.modifiers.contains(UiActionModifiers::META));
        assert!(!frame.modifiers.contains(UiActionModifiers::CONTROL));
        assert_eq!(frame.pressed_keys.len(), 1);
        assert_eq!(frame.pressed_keys[0].key, "KeyS");
        assert!(frame.pressed_keys[0].modifiers.contains(UiActionModifiers::META));
    }
}

#[test]
fn later_modifiers_do_not_turn_an_earlier_letter_into_an_accelerator() {
    let mut b = FeedBuilder::default();
    b.key("KeyA", true);
    b.key("ControlLeft", true);
    let frame = only_step(&b.finish(), false);
    assert!(!frame.select_all);
    assert_eq!(frame.pressed_keys[0].modifiers, UiActionModifiers::EMPTY);
}

/// A window feed whose mouse presses (`pressed`) or releases the primary
/// button at `pos`.
fn click_feed(pos: [f32; 2], pressed: bool) -> acacia_input_core::window_feed::WindowFramesFeed {
    use acacia_input_core::window_feed::{
        FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedPointerTransition, WindowFramesFeed,
    };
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
fn ui_port_populates_multi_tap_click_count_within_delay_and_slop() {
    use acacia_ui_api::input_port::UiInputPort;

    let mut input = crate::plugin::InputResource::new();
    let mut port = UiInputPort::default();

    // Click 1
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], false)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);

    // Click 2 within delay & slop -> click_count == 2
    input.poll_tick(0.15).unwrap();
    input.sync_ui_port(Some(&click_feed([22.0, 21.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([22.0, 21.0], false)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);

    // Click 3 after delay > 0.5s -> resets to 1
    input.poll_tick(0.75).unwrap();
    input.sync_ui_port(Some(&click_feed([22.0, 21.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);
}

#[test]
fn a_cancelled_press_reports_cancel_not_up_and_breaks_the_click_streak() {
    use acacia_ui_api::input::UiPointerButton;
    use acacia_ui_api::input_port::UiInputPort;

    let cancel_feed = |pos| {
        let mut feed = click_feed(pos, false);
        feed.windows[0].pointers[0].transitions[0].canceled = true;
        feed
    };
    let mut input = crate::plugin::InputResource::new();
    let mut port = UiInputPort::default();
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], true)), &mut port);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], false)), &mut port);

    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&cancel_feed([20.0, 20.0])), &mut port);
    let edge = port.frames[0].pointer_steps[0].all[0];
    assert_eq!(edge.cancel, Some(UiPointerButton::Primary));
    assert_eq!(edge.up, None, "a cancelled press never comes up");
    assert_eq!(edge.click_count, 1);
    let last = port.frames[0].pointer_steps.last().unwrap().all[0];
    assert_eq!(last.cancel, None, "the cancel belongs to its edge alone");

    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&click_feed([20.0, 20.0], true)), &mut port);
    assert_eq!(
        port.frames[0].pointer_steps[0].all[0].click_count, 1,
        "a cancelled press chains into no multi-click"
    );
}

#[test]
fn ui_text_input_blocks_gameplay_and_locks_non_rebindable_keys_only_while_claimed() {
    use crate::rebind::{BindingError, InputCompositePart};
    use crate::types::ActionValue;
    use acacia_input_core::control_path::DeviceId;
    use acacia_input_core::provider::{InputProvider, MockProvider, QueuedInputEvent};
    use acacia_ui_api::input_port::{UiInputPort, UiWindowReport};
    use std::sync::{Arc, Mutex};

    struct SharedProvider(Arc<Mutex<MockProvider>>);
    impl InputProvider for SharedProvider {
        fn poll(
            &mut self,
            events: &mut Vec<crate::RawInputEvent>,
            text_events: &mut Vec<crate::raw::TextInputEvent>,
            controls: &mut crate::ControlPathInterner,
        ) {
            self.0.lock().unwrap().poll(events, text_events, controls);
        }
        fn devices(&self) -> &[crate::provider::DeviceInfo] {
            &[]
        }
        fn set_haptics(&mut self, _: DeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: DeviceId) {}
    }

    use acacia_app::SettingsProvider;
    let project = r#"
type = "InputSettings"
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#;
    let toml = r#"
type = "InputActionMapAsset"
[maps.gameplay.actions.Attack]
type = "Button"
[[maps.gameplay.actions.Attack.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/KeyA"

[maps.gameplay.actions.Jump]
type = "Button"
[[maps.gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#;
    let table = acacia_app::settings::decode_authored_settings_table(project.as_bytes()).unwrap();
    let settings = crate::InputSettings::from_settings_table(&table).unwrap();
    let mut tmp_world = acacia_ecs::World::new();
    tmp_world.insert_resource(crate::plugin::InputResource::new());
    settings.prepare_apply(&tmp_world).unwrap()(&mut tmp_world);
    let mut input = tmp_world.remove_resource::<crate::plugin::InputResource>().unwrap();
    let cfg = crate::config::InputConfig::from_asset_toml(toml).unwrap();
    let prepared = input.prepare_asset_maps("gameplay", &cfg).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let mut port = UiInputPort::default();
    input.enable_ui_actions();

    let mock = Arc::new(Mutex::new(MockProvider::with_keyboard_and_mouse()));
    // Register keyboard device once via add_provider alongside shared queue
    input.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
    input.add_provider(Box::new(SharedProvider(Arc::clone(&mock))));

    let user = input.primary_user();
    input.set_scheme(user, "KeyboardMouse").unwrap();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "gameplay".to_owned(),
            priority: 0,
            map: "gameplay".to_owned(),
            blocking: crate::InputBlocking::None,
        })
        .expect("gameplay context should fit");
    let jump_id = input.action_maps.action_id("gameplay/Jump").unwrap();
    let attack_id = input.action_maps.action_id("gameplay/Attack").unwrap();
    let jump_slot = input
        .binding_slot(user, jump_id, "KeyboardMouse", 0, InputCompositePart::None)
        .unwrap();

    // Before text-input claim: gameplay receives KeyA and text-editing keys ARE rebindable!
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: ActionValue::Bool(true),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        input
            .primary()
            .intent_log
            .was_pressed_this_frame(attack_id, input.frame),
        "gameplay Attack fires while no UI text-input claim is active"
    );
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: ActionValue::Bool(false),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        input.override_binding(&jump_slot, "Keyboard/Backspace").is_ok(),
        "text-editing keys remain rebindable when no text-input claim is active"
    );
    assert!(input.override_binding(&jump_slot, "Keyboard/Space").is_ok());

    // Push UI text-input claim via UiWindowReport
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        focused: true,
        modal_active: false,
        text_input_claimed: true,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);

    // While text-input claim is active, non-rebindable text-edit keys are rejected cleanly.
    for key in [
        "Keyboard/Backspace",
        "Keyboard/Delete",
        "Keyboard/Home",
        "Keyboard/End",
        "Keyboard/ArrowLeft",
    ] {
        assert_eq!(
            input.override_binding(&jump_slot, key),
            Err(BindingError::ReservedForTextEditing { path: key.to_owned() })
        );
    }

    // Pressing KeyA while text input is active must NOT fire gameplay Attack!
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: ActionValue::Bool(true),
    });
    let mut feed = acacia_input_core::window_feed::WindowFramesFeed::default();
    feed.windows.push(WindowFeedFrame {
        window: 0,
        scale_factor: 1.0,
        focused: true,
        focus_lost: false,
        keyboard_modifiers: FeedKeyModifiers::default(),
        current_modifiers: FeedKeyModifiers::default(),
        key_transitions: Vec::new(),
        key_presses: vec![FeedKeyPress {
            control_path: "Keyboard/KeyA".into(),
            modifiers: FeedKeyModifiers::default(),
            text_before: 1,
            pointer_sequence: 0,
        }],
        text_events: vec![FeedTextEvent::Committed("a".into())],
        text_pointer_sequences: vec![0],
        composition: FeedComposition::default(),
        pointers: Vec::new(),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    input.sync_ui_port(Some(&feed), &mut port);
    assert!(
        !input
            .primary()
            .intent_log
            .was_pressed_this_frame(attack_id, input.frame),
        "UiTextInput claim blocks gameplay Attack key"
    );
    assert_eq!(
        port.frames[0].key_steps[0].text_events,
        vec![acacia_ui_api::input_port::UiInputTextEvent::Committed("a".into())]
    );

    // Clear text-input claim -> keys become rebindable again, and gameplay resumes.
    input.apply_ui_reports(&[UiWindowReport::default()]);
    assert!(input.override_binding(&jump_slot, "Keyboard/Backspace").is_ok());

    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: ActionValue::Bool(false),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: ActionValue::Bool(true),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        input
            .primary()
            .intent_log
            .was_pressed_this_frame(attack_id, input.frame),
        "releasing UiTextInput lets gameplay Attack fire again"
    );
}

include!("contexts.rs");

mod contracts;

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
fn a_wheel_report_keeps_its_unit_and_its_own_count() {
    use acacia_input_core::window_feed::{
        FeedPointer, FeedPointerKind, FeedPointerSample, FeedWheel, FeedWheelPhase, FeedWheelUnit, WindowFramesFeed,
    };
    use acacia_ui_api::input::UiWheelDeltaMode;
    use acacia_ui_api::input_port::UiInputPort;

    let mut input = crate::plugin::InputResource::new();
    let mut port = UiInputPort::default();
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
    input.sync_ui_port(Some(&feed), &mut port);

    let wheels = &port.frames[0].pointer_steps.last().unwrap().wheels;
    assert_eq!(wheels.len(), 2);
    assert_eq!(wheels[0].delta_mode, UiWheelDeltaMode::Line);
    assert_eq!(wheels[0].raw_delta, [0.0, -2.0], "a line report counts lines");
    assert_eq!(wheels[0].travel, [0.0, -120.0]);
    assert_eq!(wheels[1].delta_mode, UiWheelDeltaMode::Pixel);
    assert_eq!(
        wheels[1].raw_delta,
        [4.0, 2.0],
        "a pixel report counts the window's logical pixels"
    );
    assert_eq!(wheels[1].travel, [4.0, 2.0]);
}

#[test]
fn the_window_feed_carries_the_platform_click_limits_and_menu_convention() {
    use acacia_input_core::window_feed::{FeedDoubleClick, WindowFramesFeed};
    use acacia_ui_api::input_port::UiInputPort;

    assert!(WindowFramesFeed::default().context_menu_on_press);
    for on_press in [false, true] {
        let mut input = crate::plugin::InputResource::new();
        let mut port = UiInputPort::default();
        let mut feed = WindowFramesFeed {
            context_menu_on_press: on_press,
            ..WindowFramesFeed::default()
        };
        feed.windows.push(FeedBuilder::default().finish());
        input.sync_ui_port(Some(&feed), &mut port);
        assert_eq!(port.frames[0].context_menu_on_press, on_press);
    }

    // Two clicks 0.8 seconds apart chain under a 0.9 second setting, where
    // the half-second default would not.
    let mut input = crate::plugin::InputResource::new();
    let mut port = UiInputPort::default();
    let slow = |pos, pressed| WindowFramesFeed {
        double_click: FeedDoubleClick {
            interval_secs: 0.9,
            slop_logical: 5.0,
        },
        ..click_feed(pos, pressed)
    };
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&slow([20.0, 20.0], true)), &mut port);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&slow([20.0, 20.0], false)), &mut port);
    input.poll_tick(0.8).unwrap();
    input.sync_ui_port(Some(&slow([20.0, 20.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);
}
