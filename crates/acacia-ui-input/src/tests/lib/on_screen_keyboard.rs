#[test]
fn html_input_attributes_map_to_window_text_input_purpose() {
    use acacia_window::{TextInputPurpose, WindowCommand, WindowCommands};

    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 400px; display: flex; flex-direction: column; }
        input, textarea { width: 200px; height: 24px; }
    </style></head><body>
        <input id="plain" type="text">
        <input id="num" type="number">
        <input id="dec" type="number" inputmode="decimal">
        <input id="digits" inputmode="numeric">
        <input id="email" type="email">
        <input id="url" type="url">
        <input id="pw" type="password">
        <input id="search" type="search">
        <input id="tel" type="tel">
        <input id="phone_mode" inputmode="tel">
        <textarea id="notes"></textarea>
    </body></html>"#;

    let (mut world, entity) = input_canvas(markup, 400, 400);
    let cases = [
        ("#plain", TextInputPurpose::Text),
        ("#num", TextInputPurpose::Number),
        ("#dec", TextInputPurpose::Decimal),
        ("#digits", TextInputPurpose::Number),
        ("#email", TextInputPurpose::Email),
        ("#url", TextInputPurpose::Url),
        ("#pw", TextInputPurpose::Password),
        ("#search", TextInputPurpose::Search),
        ("#tel", TextInputPurpose::Phone),
        ("#phone_mode", TextInputPurpose::Phone),
        ("#notes", TextInputPurpose::Text),
    ];

    for (selector, expected_win) in cases {
        let node = node_index(&world, entity, selector);
        let elem = self::canvas(&world, entity).identify(node);
        with_canvas_mut(&mut world, entity, |world, state| {
            acacia_ui_mount::try_presentation_focus(world, state, None, entity, elem).unwrap();
        });
        drive_window_pointer(&mut world, [0.0, 0.0], &[]);
        step_ui_input(&mut world);
        assert_eq!(
            world.resource::<WindowState>().text_input_purpose,
            expected_win,
            "selector {selector} window purpose"
        );
    }

    assert!(
        world
            .resource::<WindowCommands>()
            .queue
            .iter()
            .any(|cmd| matches!(cmd, WindowCommand::SetTextInputPurpose { purpose: TextInputPurpose::Email, .. }))
    );
}

#[test]
fn gamepad_modal_osk_opens_types_updates_env_inset_commits_and_respects_cancel_and_native_osk() {
    use std::sync::{Arc, Mutex};

    use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider};
    use acacia_input::types::InputControlBindingKind;
    use acacia_input::{InputDeviceId, InputResource, InputValue, QueuedInputEvent};
    use acacia_window::{TextInputPurpose, WindowEvent, WindowEventKind, WindowInputFrames};

    struct PadProvider {
        devices: Vec<InputDeviceDescription>,
        queue: Arc<Mutex<Vec<QueuedInputEvent>>>,
    }

    impl InputProvider for PadProvider {
        fn poll(
            &mut self,
            events: &mut Vec<acacia_input::RawInputEvent>,
            _text_events: &mut Vec<acacia_input::raw::TextInputEvent>,
            controls: &mut acacia_input::ControlPathInterner,
        ) {
            let mut guard = self.queue.lock().unwrap();
            events.extend(guard.drain(..).map(|ev| ev.intern(controls)));
        }
        fn devices(&self) -> &[InputDeviceDescription] {
            &self.devices
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 960px; height: 540px; }
        #hud { width: 400px; height: 200px; padding-bottom: env(keyboard-inset-bottom, 0px); }
        #email, #pw, #num, #url, #dec, #tel { width: 200px; height: 30px; }
    </style></head><body>
        <div id="hud">
            <input id="email" type="email" value="a">
            <input id="pw" type="password" value="init">
            <input id="num" type="number">
            <input id="url" type="url">
            <input id="dec" inputmode="decimal">
            <input id="tel" type="tel">
        </div>
    </body></html>"#;

    let (mut world, base) = input_canvas(markup, 960, 540);
    world.insert_resource(UIOnScreenKeyboard::default());

    let queue = Arc::new(Mutex::new(Vec::<QueuedInputEvent>::new()));
    let mut input = InputResource::new();
    input.set_provider(Box::new(PadProvider {
        devices: vec![InputDeviceDescription {
            id: InputDeviceId(2),
            layout: "Gamepad".into(),
            name: "Gamepad".to_owned(),
            platform_user: None,
            controls: vec![
                ControlInfo::new("DpadRight", InputControlBindingKind::Button),
                ControlInfo::new("South", InputControlBindingKind::Button),
                ControlInfo::new("East", InputControlBindingKind::Button),
            ],
        }],
        queue: Arc::clone(&queue),
    }));
    input.enable_ui_actions();
    world.insert_resource(input);

    let hud = node_index(&world, base, "#hud");
    let email = node_index(&world, base, "#email");
    let email_elem = self::canvas(&world, base).identify(email);
    with_canvas_mut(&mut world, base, |world, state| {
        acacia_ui_mount::try_presentation_focus(world, state, None, base, email_elem).unwrap();
    });
    publish_ui_context_claims(&mut world);

    let send_gamepad_button = |world: &mut World, control: &'static str| {
        world.resource_mut::<WindowInputFrames>().begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().clear();
        queue.lock().unwrap().push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: control.into(),
            value: InputValue::Bool(true),
        });
        step_ui_input(world);
        queue.lock().unwrap().push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: control.into(),
            value: InputValue::Bool(false),
        });
        world.resource_mut::<WindowInputFrames>().begin_frame();
        step_ui_input(world);
    };

    // 1. Hardware keyboard Enter must NOT open the gamepad fallback OSK.
    world.resource_mut::<WindowInputFrames>().begin_frame();
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::KeyboardInput {
            control_path: "Keyboard/Enter".into(),
            pressed: true,
        },
    });
    step_ui_input(&mut world);
    assert!(!world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));

    // 2. When native touch OSK is active, gamepad submit skips opening modal fallback OSK.
    world.resource_mut::<WindowState>().native_touch_osk_active = true;
    send_gamepad_button(&mut world, "Gamepad/South");
    assert!(!world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    world.resource_mut::<WindowState>().native_touch_osk_active = false;

    // 3. Gamepad UI/Submit opens modal OSK with Email layout & writes WindowState::keyboard_inset_bottom.
    send_gamepad_button(&mut world, "Gamepad/South");
    assert!(world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_purpose(PRIMARY_WINDOW_ID),
        Some(TextInputPurpose::Email)
    );
    assert_eq!(
        world.resource::<acacia_window::WindowState>().keyboard_inset_bottom,
        crate::osk::OSK_KEYBOARD_INSET_HEIGHT
    );

    // CSS env(keyboard-inset-bottom) updates #hud padding_bottom when frame context + restyle/style run.
    ui_frame_context_system(&mut world);
    ui_css_restyle_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        self::canvas(&world, base).style(&world, hud).padding.bottom,
        acacia_ui_style::LengthPercentage::Px(crate::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );

    let osk_canvas = world
        .resource::<UIOnScreenKeyboard>()
        .active_canvas(PRIMARY_WINDOW_ID)
        .expect("OSK canvas spawned");
    {
        let st = self::canvas(&world, osk_canvas);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&st);
        assert!(
            view.pre_order().any(|n| view.value(n, "acacia-osk-key") == Some("char:@")),
            "email layout exposes '@' key"
        );
    }

    // 4. UI/Navigate Right + UI/Submit activates 'w' on the OSK layout.
    send_gamepad_button(&mut world, "Gamepad/DpadRight");
    send_gamepad_button(&mut world, "Gamepad/South");
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_draft(PRIMARY_WINDOW_ID),
        Some("aw")
    );

    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:@");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "shift");
    {
        let st = self::canvas(&world, osk_canvas);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&st);
        let q_upper = view.pre_order().any(|n| {
            view.value(n, "acacia-osk-key") == Some("char:Q")
                && st.direct_text_content(&world, n).as_deref() == Some("Q")
        });
        assert!(q_upper, "shift updates alpha slot keys and labels to uppercase");
    }
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:x");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "symbols");
    {
        let st = self::canvas(&world, osk_canvas);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&st);
        let first_symbol = view.pre_order().any(|n| {
            view.value(n, "acacia-osk-key") == Some("char:1")
                && st.direct_text_content(&world, n).as_deref() == Some("1")
        });
        let toggle_abc = view.pre_order().any(|n| {
            view.value(n, "acacia-osk-key") == Some("symbols")
                && st.direct_text_content(&world, n).as_deref() == Some("ABC")
        });
        assert!(first_symbol, "symbols switches alpha slots to symbol bank");
        assert!(toggle_abc, "symbols toggles its own key label to ABC");
    }
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "backspace");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:y");
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_draft(PRIMARY_WINDOW_ID),
        Some("aw@y")
    );

    // Commit via Done key -> writes draft into #email, clears inset & OSK, restores focus.
    world.resource_mut::<acacia_events::EngineEventQueue>().clear();
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "done");
    assert!(!world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(world.resource::<acacia_window::WindowState>().keyboard_inset_bottom, 0.0);
    assert_eq!(
        self::canvas(&world, base).direct_text_content(&world, email).as_deref(),
        Some("aw@y")
    );
    assert_eq!(focused(&world, base), Some(email));
    assert!(frame_kinds(&world).contains(&(UIEventId::Submit, UIEventPhase::End)));

    ui_frame_context_system(&mut world);
    ui_css_restyle_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        self::canvas(&world, base).style(&world, hud).padding.bottom,
        acacia_ui_style::LengthPercentage::Px(0.0)
    );

    // 5. Open on Password field, type character (draft masked in preview), then Cancel via UI/Cancel.
    let pw = node_index(&world, base, "#pw");
    let pw_elem = self::canvas(&world, base).identify(pw);
    with_canvas_mut(&mut world, base, |world, state| {
        acacia_ui_mount::try_presentation_focus(world, state, None, base, pw_elem).unwrap();
    });
    publish_ui_context_claims(&mut world);
    send_gamepad_button(&mut world, "Gamepad/South");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:z");
    let pw_osk_canvas = world
        .resource::<UIOnScreenKeyboard>()
        .active_canvas(PRIMARY_WINDOW_ID)
        .unwrap();
    let draft_node = node_index(&world, pw_osk_canvas, "#osk-draft");
    assert_eq!(
        self::canvas(&world, pw_osk_canvas)
            .direct_text_content(&world, draft_node)
            .as_deref(),
        Some("*****")
    );
    send_gamepad_button(&mut world, "Gamepad/East");
    assert!(!world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(
        self::canvas(&world, base).direct_text_content(&world, pw).as_deref(),
        Some("init")
    );
    assert_eq!(focused(&world, base), Some(pw));

    // 6. Verify purpose-tailored layouts (Number excludes '@', Decimal has '.', Phone has '#', Url has '/').
    for (selector, expected_key, forbidden_key) in [
        ("#num", "char:5", Some("char:@")),
        ("#dec", "char:.", None),
        ("#tel", "char:#", None),
        ("#url", "char:/", None),
    ] {
        let node = node_index(&world, base, selector);
        let elem = self::canvas(&world, base).identify(node);
        with_canvas_mut(&mut world, base, |world, state| {
            acacia_ui_mount::try_presentation_focus(world, state, None, base, elem).unwrap();
        });
        publish_ui_context_claims(&mut world);
        send_gamepad_button(&mut world, "Gamepad/South");
        let c = world
            .resource::<UIOnScreenKeyboard>()
            .active_canvas(PRIMARY_WINDOW_ID)
            .unwrap();
        {
            let st = self::canvas(&world, c);
            let views = UIWorldViews::new(&world);
            let view = views.tree(&st);
            let has_key = |k: &str| view.pre_order().any(|n| view.value(n, "acacia-osk-key") == Some(k));
            assert!(has_key(expected_key), "layout for {selector} must include {expected_key}");
            if let Some(forbidden) = forbidden_key {
                assert!(
                    !has_key(forbidden),
                    "layout for {selector} must not include {forbidden}"
                );
            }
        }
        crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "cancel");
    }
}
