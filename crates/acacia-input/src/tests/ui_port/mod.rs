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

#[test]
fn ui_port_populates_multi_tap_click_count_within_delay_and_slop() {
    use acacia_input_core::window_feed::{
        FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedPointerTransition, WindowFramesFeed,
    };
    use acacia_ui_api::input_port::UiInputPort;

    let mut input = crate::plugin::InputResource::new();
    let mut port = UiInputPort::default();

    let feed_click = |pos: [f32; 2], pressed: bool| -> WindowFramesFeed {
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
    };

    // Click 1
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&feed_click([20.0, 20.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&feed_click([20.0, 20.0], false)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);

    // Click 2 within delay & slop -> click_count == 2
    input.poll_tick(0.15).unwrap();
    input.sync_ui_port(Some(&feed_click([22.0, 21.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);
    input.poll_tick(0.05).unwrap();
    input.sync_ui_port(Some(&feed_click([22.0, 21.0], false)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 2);

    // Click 3 after delay > 0.5s -> resets to 1
    input.poll_tick(0.75).unwrap();
    input.sync_ui_port(Some(&feed_click([22.0, 21.0], true)), &mut port);
    assert_eq!(port.frames[0].pointer_steps[0].all[0].click_count, 1);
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

#[test]
fn cursor_ownership_arbitrates_script_ui_auto_ui_explicit_and_modal() {
    use acacia_input_core::cursor::{CursorIcon, CursorRequest, CursorState};
    use acacia_ui_api::input::UiCursorIcon;
    use acacia_ui_api::input_port::{UiCursorRequest, UiWindowReport};

    let mut input = crate::plugin::InputResource::new();
    let mut cursor = CursorState::new();

    // 1. Script requests Crosshair, UI hovers cursor:auto (owns_pointer = false) -> Script wins.
    input.set_script_cursor_request(0, Some(CursorRequest::Icon(CursorIcon::Crosshair)));
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        focused: false,
        modal_active: false,
        text_input_claimed: false,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Crosshair, None)]);

    // 2. UI hovers explicit cursor:pointer (owns_pointer = true) -> UI overrides Script.
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        focused: false,
        modal_active: false,
        text_input_claimed: false,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: true,
        cursor_request: Some(UiCursorRequest::Icon(UiCursorIcon::Pointer)),
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Pointer, None)]);

    // 3. Modal active with owns_pointer = false (backdrop) -> Modal owns pointer with None -> Default (beats Script!).
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        focused: true,
        modal_active: true,
        text_input_claimed: false,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Default, None)]);

    // 4. Modal closes, still over cursor:auto UI -> Script Crosshair returns.
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        focused: false,
        modal_active: false,
        text_input_claimed: false,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Crosshair, None)]);
}

#[test]
fn ui_screen_claims_sync_context_stack_and_prompts_resolve_across_providers() {
    use acacia_app::SettingsProvider;
    use acacia_core::AssetId;
    use acacia_input_core::control_path::DeviceId;
    use acacia_input_core::provider::{DeviceInfo, InputProvider, MockProvider};
    use acacia_ui_api::input_port::{UiInputDeviceKind, UiInputPort, UiScreenContextClaim, UiWindowReport};

    struct PadPromptProvider {
        inner: MockProvider,
        south_label: &'static str,
        south_glyph: AssetId,
    }

    impl InputProvider for PadPromptProvider {
        fn poll(
            &mut self,
            events: &mut Vec<crate::RawInputEvent>,
            text_events: &mut Vec<crate::raw::TextInputEvent>,
            controls: &mut crate::ControlPathInterner,
        ) {
            self.inner.poll(events, text_events, controls);
        }
        fn devices(&self) -> &[DeviceInfo] {
            self.inner.devices()
        }
        fn display_name(&self, _device_id: DeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
            (control == "Gamepad/South").then_some(std::borrow::Cow::Borrowed(self.south_label))
        }
        fn glyph(&self, _device_id: DeviceId, control: &str) -> Option<AssetId> {
            (control == "Gamepad/South").then_some(self.south_glyph)
        }
        fn set_haptics(&mut self, _: DeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: DeviceId) {}
    }

    let project = r#"
type = "InputSettings"
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.schemes.Xbox]
requires = ["Gamepad"]

[input.schemes.PlayStation]
requires = ["Gamepad"]
"#;
    let map_toml = r#"
type = "InputActionMapAsset"
[maps.gameplay.actions.Attack]
type = "Button"
[[maps.gameplay.actions.Attack.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/KeyA"

[maps.menu.actions.Confirm]
type = "Button"
[[maps.menu.actions.Confirm.bindings]]
scheme = "Xbox"
path = "Gamepad/South"
[[maps.menu.actions.Confirm.bindings]]
scheme = "PlayStation"
path = "Gamepad/South"
[[maps.menu.actions.Confirm.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Enter"
"#;

    let table = acacia_app::settings::decode_authored_settings_table(project.as_bytes()).unwrap();
    let settings = crate::InputSettings::from_settings_table(&table).unwrap();
    let mut tmp = acacia_ecs::World::new();
    tmp.insert_resource(crate::plugin::InputResource::new());
    settings.prepare_apply(&tmp).unwrap()(&mut tmp);
    let mut input = tmp.remove_resource::<crate::plugin::InputResource>().unwrap();
    let cfg = crate::config::InputConfig::from_asset_toml(map_toml).unwrap();
    let prepared = input.prepare_asset_maps("game", &cfg).unwrap();
    input.apply_prepared_asset_maps(prepared);
    input.enable_ui_actions();

    let xbox_glyph = AssetId::new();
    let ps_glyph = AssetId::new();
    input.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
    input.add_provider(Box::new(PadPromptProvider {
        inner: MockProvider::with_devices(vec![DeviceInfo {
            id: DeviceId(51),
            layout: "Gamepad".into(),
            name: "Xbox Controller".to_owned(),
            platform_user: None,
            controls: Vec::new(),
        }]),
        south_label: "A",
        south_glyph: xbox_glyph,
    }));
    input.add_provider(Box::new(PadPromptProvider {
        inner: MockProvider::with_devices(vec![DeviceInfo {
            id: DeviceId(52),
            layout: "Gamepad".into(),
            name: "DualSense Controller".to_owned(),
            platform_user: None,
            controls: Vec::new(),
        }]),
        south_label: "Cross",
        south_glyph: ps_glyph,
    }));

    let user = input.primary_user();
    input.set_scheme(user, "Xbox").unwrap();

    let mut port = UiInputPort::default();
    input.poll_tick(0.016).unwrap();
    input.sync_ui_port(None, &mut port);

    // Active scheme resolves Xbox metadata, while explicit scheme overrides resolve both Xbox and PlayStation.
    let active_submit = port
        .resolve_prompt("menu/Confirm", None)
        .expect("active Confirm prompt");
    assert_eq!(active_submit.device_kind, UiInputDeviceKind::Gamepad);
    assert_eq!(active_submit.control_path.as_deref(), Some("Gamepad/South"));
    assert!(active_submit.display_name == "A" || active_submit.display_name == "Cross");

    // Screen flow claim sync onto ContextStack: pushing modal screen blocks gameplay, popping restores it.
    let screen_claim = UiScreenContextClaim {
        screen_id: 7,
        priority: 10,
        name: "pause-screen".to_owned(),
        map: "menu".to_owned(),
        modal: true,
    };
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        modal_active: true,
        screens: vec![screen_claim],
        ..Default::default()
    }]);
    let menu_ctx = input
        .primary()
        .context_stack
        .iter()
        .find(|entry| entry.descriptor.name == "pause-screen")
        .expect("screen claim pushed to ContextStack");
    assert_eq!(menu_ctx.descriptor.map, "menu");
    assert!(menu_ctx.blocks_keyboard());
    assert_eq!(menu_ctx.descriptor.blocking, crate::InputBlocking::BoundControls);
    assert_eq!(
        menu_ctx.system_role,
        Some(crate::context::SystemContextRole::UiScreen {
            window: 0,
            screen_id: 7
        })
    );
    assert!(
        input.primary().context_stack.iter().any(|entry| {
            entry.system_role == Some(crate::context::SystemContextRole::UiModal { window: 0 })
                && entry.descriptor.blocking == crate::InputBlocking::All
        }),
        "modal screen also keeps UI modal blocker active below it"
    );

    // Clear screen claims -> screen context pops off ContextStack cleanly.
    input.apply_ui_reports(&[UiWindowReport {
        window: 0,
        modal_active: false,
        screens: Vec::new(),
        ..Default::default()
    }]);
    assert!(
        !input
            .primary()
            .context_stack
            .iter()
            .any(|entry| entry.descriptor.name == "pause-screen")
    );
}
