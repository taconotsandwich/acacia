#[test]
fn cursor_ownership_arbitrates_script_ui_auto_ui_explicit_and_modal() {
    use acacia_input_core::cursor::{CursorIcon, CursorRequest, CursorState};
    use acacia_ui_api::input::UICursorIcon;
    use acacia_ui_api::input_port::{UICursorRequest, UIWindowReport};

    let mut input = crate::plugin::InputResource::new();
    let mut cursor = CursorState::new();

    // 1. Script requests Crosshair, UI hovers cursor:auto (owns_pointer = false) -> Script wins.
    input.set_script_cursor_request(0, Some(CursorRequest::Icon(CursorIcon::Crosshair)));
    input.apply_ui_reports(&[UIWindowReport {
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
    input.apply_ui_reports(&[UIWindowReport {
        window: 0,
        focused: false,
        modal_active: false,
        text_input_claimed: false,
        claims_all_keys: false,
        claimed_keys: Vec::new(),
        owns_pointer: true,
        cursor_request: Some(UICursorRequest::Icon(UICursorIcon::Pointer)),
        ..Default::default()
    }]);
    input.resolve_window_cursors(&mut cursor, false);
    assert_eq!(cursor.take_window_appearances(), vec![(0, CursorIcon::Pointer, None)]);

    // 3. Modal active with owns_pointer = false (backdrop) -> Modal owns pointer with None -> Default (beats Script!).
    input.apply_ui_reports(&[UIWindowReport {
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
    input.apply_ui_reports(&[UIWindowReport {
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
    use acacia_input_core::control_path::InputDeviceId;
    use acacia_input_core::provider::{InputDeviceDescription, InputProvider, MockProvider};
    use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPort, UIScreenContextClaim, UIWindowReport};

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
type = "InputSettingsAsset"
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

    let mut port = UIInputPort::default();
    input.poll_tick(0.016).unwrap();
    input.sync_ui_port(None, &mut port);

    // Active scheme resolves Xbox metadata, while explicit scheme overrides resolve both Xbox and PlayStation.
    let active_submit = port
        .resolve_prompt("menu/Confirm", None)
        .expect("active Confirm prompt");
    assert_eq!(active_submit.device_kind, UIInputDeviceKind::Gamepad);
    assert_eq!(active_submit.control_path.as_deref(), Some("Gamepad/South"));
    assert!(active_submit.display_name == "A" || active_submit.display_name == "Cross");

    // Screen flow claim sync onto ContextStack: pushing modal screen blocks gameplay, popping restores it.
    let screen_claim = UIScreenContextClaim {
        screen_id: 7,
        priority: 10,
        name: "pause-screen".to_owned(),
        map: "menu".to_owned(),
        modal: true,
    };
    input.apply_ui_reports(&[UIWindowReport {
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
        Some(crate::context::SystemContextRole::UIScreen {
            window: 0,
            screen_id: 7
        })
    );
    assert!(
        input.primary().context_stack.iter().any(|entry| {
            entry.system_role == Some(crate::context::SystemContextRole::UIModal { window: 0 })
                && entry.descriptor.blocking == crate::InputBlocking::All
        }),
        "modal screen also keeps UI modal blocker active below it"
    );

    // Clear screen claims -> screen context pops off ContextStack cleanly.
    input.apply_ui_reports(&[UIWindowReport {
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
