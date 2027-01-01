use std::sync::{Arc, Mutex};

use acacia_app::SettingsProvider;
use acacia_core::AssetId;
use acacia_input_core::control_path::InputDeviceId;
use acacia_input_core::cursor::{CursorIcon, CursorRequest, CursorState};
use acacia_input_core::provider::{InputDeviceDescription, InputProvider, MockProvider, QueuedInputEvent};

use super::{InputDeviceKind, UIWindowContextClaim};
use crate::context::SystemContextRole;
use crate::rebind::{BindingError, InputCompositePart};
use crate::types::InputValue;
use crate::{Input, engine::InputState};

#[test]
fn ui_text_input_blocks_gameplay_and_locks_non_rebindable_keys_only_while_claimed() {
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
        fn devices(&self) -> &[InputDeviceDescription] {
            &[]
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let project = r#"
type = "acacia.input.inputsettings"
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#;
    let toml = r#"
type = "acacia.input.inputactionmap"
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
    tmp_world.insert_resource(Input::new());
    settings.prepare_apply(&tmp_world).unwrap()(&mut tmp_world);
    let mut input = InputState::from_input(tmp_world.remove_resource::<Input>().unwrap());
    let cfg = crate::config::InputConfig::from_asset_toml(toml).unwrap();
    let prepared = input.prepare_asset_maps("gameplay", &cfg).unwrap();
    input.apply_prepared_asset_maps(prepared);
    input.enable_ui_actions();

    let mock = Arc::new(Mutex::new(MockProvider::with_keyboard_and_mouse()));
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

    // Before text-input claim: gameplay receives KeyA and text-editing keys are rebindable.
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: InputValue::Button(true),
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
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: InputValue::Button(false),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        input.override_binding(&jump_slot, "Keyboard/Backspace").is_ok(),
        "text-editing keys remain rebindable when no text-input claim is active"
    );
    assert!(input.override_binding(&jump_slot, "Keyboard/Space").is_ok());

    // Push UI text-input claim.
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        focused: true,
        text_input_claimed: true,
        ..Default::default()
    }]);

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

    // Pressing KeyA while text input is active must not fire gameplay Attack.
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: InputValue::Button(true),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        !input
            .primary()
            .intent_log
            .was_pressed_this_frame(attack_id, input.frame),
        "UITextInput claim blocks gameplay Attack key"
    );

    // Clear text-input claim: keys become rebindable again and gameplay resumes.
    input.apply_ui_context_claims(&[UIWindowContextClaim::default()]);
    assert!(input.override_binding(&jump_slot, "Keyboard/Backspace").is_ok());

    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: InputValue::Button(false),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    mock.lock().unwrap().enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyA".into(),
        value: InputValue::Button(true),
    });
    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(
        input
            .primary()
            .intent_log
            .was_pressed_this_frame(attack_id, input.frame),
        "releasing UITextInput lets gameplay Attack fire again"
    );
}

#[test]
fn cursor_ownership_arbitrates_script_ui_auto_ui_explicit_and_modal() {
    let mut input = InputState::new();
    let mut cursor = CursorState::new();

    // 1. Script requests Crosshair, UI hovers cursor:auto (owns_pointer = false) -> Script wins.
    input.set_script_cursor_request(0, Some(CursorRequest::Icon(CursorIcon::Crosshair)));
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Crosshair, None)]);

    // 2. UI hovers explicit cursor:pointer (owns_pointer = true) -> UI overrides Script.
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        owns_pointer: true,
        cursor_request: Some(CursorRequest::Icon(CursorIcon::Pointer)),
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Pointer, None)]);

    // 3. Modal active with owns_pointer = false (backdrop) -> Modal owns pointer with None -> Default (beats Script).
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        focused: true,
        modal_active: true,
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Default, None)]);

    // 4. Modal closes, still over cursor:auto UI -> Script Crosshair returns.
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        owns_pointer: false,
        cursor_request: None,
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Crosshair, None)]);
}

/// A script's request reads back while it stands, for its own window and
/// whatever outranks it.
#[test]
fn a_scripts_cursor_request_reads_back_while_it_stands() {
    let crosshair = CursorRequest::Icon(CursorIcon::Crosshair);
    let mut input = InputState::new();
    assert_eq!(input.script_cursor_request(0), None);

    input.set_script_cursor_request(0, Some(crosshair.clone()));
    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        owns_pointer: true,
        cursor_request: Some(CursorRequest::Icon(CursorIcon::Pointer)),
        ..Default::default()
    }]);
    assert_eq!(input.script_cursor_request(0), Some(&crosshair));
    assert_eq!(input.script_cursor_request(1), None);

    input.set_script_cursor_request(0, None);
    assert_eq!(input.script_cursor_request(0), None);
}

#[test]
fn ui_modal_claims_sync_context_stack_and_prompts_resolve_across_providers() {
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
        fn devices(&self) -> &[InputDeviceDescription] {
            self.inner.devices()
        }
        fn display_name(&self, _device_id: InputDeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
            (control == "Gamepad/South").then_some(std::borrow::Cow::Borrowed(self.south_label))
        }
        fn glyph(&self, _device_id: InputDeviceId, control: &str) -> Option<AssetId> {
            (control == "Gamepad/South").then_some(self.south_glyph)
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let project = r#"
type = "acacia.input.inputsettings"
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.schemes.Xbox]
requires = ["Gamepad"]

[input.schemes.PlayStation]
requires = ["Gamepad"]
"#;
    let map_toml = r#"
type = "acacia.input.inputactionmap"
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
    tmp.insert_resource(Input::new());
    settings.prepare_apply(&tmp).unwrap()(&mut tmp);
    let mut input = InputState::from_input(tmp.remove_resource::<Input>().unwrap());
    let cfg = crate::config::InputConfig::from_asset_toml(map_toml).unwrap();
    let prepared = input.prepare_asset_maps("game", &cfg).unwrap();
    input.apply_prepared_asset_maps(prepared);
    input.enable_ui_actions();

    let xbox_glyph = AssetId::new();
    let ps_glyph = AssetId::new();
    input.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
    input.add_provider(Box::new(PadPromptProvider {
        inner: MockProvider::with_devices(vec![InputDeviceDescription {
            id: InputDeviceId(51),
            layout: "Gamepad".into(),
            name: "Xbox Controller".to_owned(),
            platform_user: None,
            controls: Vec::new(),
        }]),
        south_label: "A",
        south_glyph: xbox_glyph,
    }));
    input.add_provider(Box::new(PadPromptProvider {
        inner: MockProvider::with_devices(vec![InputDeviceDescription {
            id: InputDeviceId(52),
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
    input.poll_tick(0.016).unwrap();

    let active_submit = input
        .resolve_action_prompt("menu/Confirm", None)
        .expect("active Confirm prompt");
    assert_eq!(active_submit.device_kind, InputDeviceKind::Gamepad);
    assert_eq!(active_submit.control_path.as_deref(), Some("Gamepad/South"));
    assert!(active_submit.display_name == "A" || active_submit.display_name == "Cross");

    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        modal_active: true,
        ..Default::default()
    }]);
    assert!(
        input.primary().context_stack.iter().any(|entry| {
            entry.system_role == Some(SystemContextRole::UIModal { window: 0 })
                && entry.descriptor.blocking == crate::InputBlocking::All
                && entry.blocks_keyboard()
        }),
        "modal claim keeps UI modal blocker active on ContextStack"
    );

    input.apply_ui_context_claims(&[UIWindowContextClaim {
        window: 0,
        modal_active: false,
        ..Default::default()
    }]);
    assert!(
        !input
            .primary()
            .context_stack
            .iter()
            .any(|entry| entry.system_role == Some(SystemContextRole::UIModal { window: 0 }))
    );
}

fn modal_windows(input: &InputState) -> Vec<u64> {
    let mut windows = input
        .primary()
        .context_stack
        .iter()
        .filter_map(|context| match context.system_role {
            Some(SystemContextRole::UIModal { window }) => Some(window),
            _ => None,
        })
        .collect::<Vec<_>>();
    windows.sort_unstable();
    windows
}

#[test]
fn modal_claim_removal_is_scoped_to_its_window() {
    let mut input = InputState::new();
    input.enable_ui_actions();
    let mut claims = [1, 2].map(|window| UIWindowContextClaim {
        window,
        modal_active: true,
        ..Default::default()
    });
    input.apply_ui_context_claims(&claims);
    assert_eq!(modal_windows(&input), [1, 2]);
    claims[0].modal_active = false;
    input.apply_ui_context_claims(&claims);
    assert_eq!(modal_windows(&input), [2]);
}

#[test]
fn enter_and_space_each_activate_with_action_maps_enabled() {
    for (key, path) in [("Enter", "Keyboard/Enter"), ("Space", "Keyboard/Space")] {
        let mut input = InputState::new();
        input.enable_ui_actions();
        let arb = input.ui_keyboard_arbitration(0);
        let actions = input.resolve_ui_keyboard_actions(&arb, key, path, false);
        assert!(actions.submit_activate, "{key}");
    }
}

#[test]
fn custom_scheme_device_kind_comes_from_its_required_layout() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.schemes.Arcade]
default = true
requires = ["Gamepad"]
[input.schemes.Desktop]
requires = ["Keyboard", "Mouse"]
"#,
    )
    .unwrap();
    let mut input = InputState::with_config(&config).unwrap();
    for (scheme, kind) in [
        ("Arcade", InputDeviceKind::Gamepad),
        ("Desktop", InputDeviceKind::KeyboardMouse),
    ] {
        input.set_scheme(input.primary_user(), scheme).unwrap();
        assert_eq!(input.active_device_kind(), kind, "{scheme}");
    }
}

const PAD: InputDeviceId = InputDeviceId(2);
const KEYBOARD: InputDeviceId = InputDeviceId(5);

type Queue = Arc<Mutex<Vec<QueuedInputEvent>>>;

/// A provider that lists `devices` and hands each poll what `queue` holds.
struct FedProvider {
    devices: Vec<InputDeviceDescription>,
    queue: Queue,
}

impl InputProvider for FedProvider {
    fn poll(
        &mut self,
        events: &mut Vec<crate::RawInputEvent>,
        _text_events: &mut Vec<crate::raw::TextInputEvent>,
        controls: &mut crate::ControlPathInterner,
    ) {
        let mut queued = self.queue.lock().unwrap();
        events.extend(queued.drain(..).map(|event| event.intern(controls)));
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }
    fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: InputDeviceId) {}
}

/// Input with no control scheme whose one provider lists `devices`, in
/// that order, and has polled once.
fn fed(devices: [(InputDeviceId, &'static str); 2]) -> (InputState, Queue) {
    let queue = Queue::default();
    let mut input = InputState::new();
    input.set_provider(Box::new(FedProvider {
        devices: devices
            .into_iter()
            .map(|(id, layout)| InputDeviceDescription {
                id,
                layout: layout.into(),
                name: layout.to_owned(),
                platform_user: None,
                controls: Vec::new(),
            })
            .collect(),
        queue: Arc::clone(&queue),
    }));
    input.poll_tick(1.0 / 60.0).unwrap();
    (input, queue)
}

/// Poll a frame in which `device` sets `control` to `value`.
fn feed(input: &mut InputState, queue: &Queue, device: InputDeviceId, control: &'static str, value: InputValue) {
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: device,
        control_path: control.into(),
        value,
    });
    input.poll_tick(1.0 / 60.0).unwrap();
}

#[test]
fn without_a_scheme_the_device_kind_is_that_of_the_device_pressed_last() {
    let (mut input, queue) = fed([(PAD, "Gamepad"), (KEYBOARD, "Keyboard")]);
    assert_eq!(
        input.active_device_kind(),
        InputDeviceKind::Gamepad,
        "before any press, the first device the providers list"
    );

    feed(&mut input, &queue, KEYBOARD, "Keyboard/KeyA", InputValue::Button(true));
    assert_eq!(input.active_device_kind(), InputDeviceKind::KeyboardMouse);
    feed(&mut input, &queue, KEYBOARD, "Keyboard/KeyA", InputValue::Button(false));
    feed(&mut input, &queue, PAD, "Gamepad/LeftStickX", InputValue::Axis(0.3));
    input.poll_tick(1.0 / 60.0).unwrap();
    input
        .reload_config(&crate::config::InputConfig::from_toml("[input]\nlog_capacity = 32\n").unwrap())
        .unwrap();
    assert_eq!(
        input.active_device_kind(),
        InputDeviceKind::KeyboardMouse,
        "a release, a drifting stick, an idle frame and a config reload keep it"
    );

    feed(&mut input, &queue, PAD, "Gamepad/South", InputValue::Button(true));
    assert_eq!(input.active_device_kind(), InputDeviceKind::Gamepad);
}

#[test]
fn the_device_pressed_last_counts_while_it_is_the_users_own() {
    let (mut input, queue) = fed([(KEYBOARD, "Keyboard"), (PAD, "Gamepad")]);
    let primary = input.primary_user();
    input.pair(primary, KEYBOARD).unwrap();
    input.pair(primary, PAD).unwrap();
    assert_eq!(
        input.active_device_kind(),
        InputDeviceKind::Gamepad,
        "before any press, the paired device with the lowest id"
    );

    feed(&mut input, &queue, KEYBOARD, "Keyboard/KeyA", InputValue::Button(true));
    assert_eq!(
        input.active_device_kind(),
        InputDeviceKind::KeyboardMouse,
        "a press on another of its devices"
    );
    feed(&mut input, &queue, PAD, "Gamepad/South", InputValue::Button(true));
    assert_eq!(input.active_device_kind(), InputDeviceKind::Gamepad);

    let second = input.add_user().unwrap();
    input.pair(second, PAD).unwrap();
    assert_eq!(
        input.active_device_kind(),
        InputDeviceKind::KeyboardMouse,
        "once another user holds the gamepad, the user's own keyboard"
    );
}
