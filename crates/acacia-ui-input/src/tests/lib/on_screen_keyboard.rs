#[test]
fn html_input_attributes_map_to_window_text_input_purpose() {
    use acacia_ui_api::input_port::UiTextInputPurpose;
    use acacia_window::{TextInputPurpose, WindowCommand, WindowCommands};

    let markup = r#"<html><head><style>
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
        ("#plain", UiTextInputPurpose::Text, TextInputPurpose::Text),
        ("#num", UiTextInputPurpose::Number, TextInputPurpose::Number),
        ("#dec", UiTextInputPurpose::Decimal, TextInputPurpose::Decimal),
        ("#digits", UiTextInputPurpose::Number, TextInputPurpose::Number),
        ("#email", UiTextInputPurpose::Email, TextInputPurpose::Email),
        ("#url", UiTextInputPurpose::Url, TextInputPurpose::Url),
        ("#pw", UiTextInputPurpose::Password, TextInputPurpose::Password),
        ("#search", UiTextInputPurpose::Search, TextInputPurpose::Search),
        ("#tel", UiTextInputPurpose::Phone, TextInputPurpose::Phone),
        ("#phone_mode", UiTextInputPurpose::Phone, TextInputPurpose::Phone),
        ("#notes", UiTextInputPurpose::Text, TextInputPurpose::Text),
    ];

    for (selector, expected_ui, expected_win) in cases {
        let node = node_index(&world, entity, selector);
        let elem = self::canvas(&world, entity).identify(node);
        acacia_ui_mount::try_presentation_focus(
            world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap(),
            None,
            entity,
            elem,
        )
        .unwrap();
        drive_window_pointer(&mut world, [0.0, 0.0], &[]);
        acacia_window::sync_window_input_feed(&mut world);
        acacia_input::sync_world_ui_input_port(&mut world);
        ui_input_system(&mut world);
        assert_eq!(
            world.resource::<WindowState>().text_input_purpose,
            expected_win,
            "selector {selector} window purpose"
        );
        assert_eq!(
            world.resource::<UiInputPort>().reports[0].text_input_purpose,
            expected_ui,
            "selector {selector} report purpose"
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
    use acacia_ui_api::UiFocusDirection;
    use acacia_ui_api::input_port::{
        UiInputDeviceKind, UiInputKeyStep, UiInputPointerStep, UiInputWindowFrame, UiTextInputPurpose,
    };
    use acacia_ui_mount::screen_flow::{UiKeyboardInsets, UiScreenStack};

    let markup = r#"<html><head><style>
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
    world.insert_resource(UiScreenStack::default());
    world.insert_resource(UiKeyboardInsets::default());
    world.insert_resource(UiOnScreenKeyboard::default());
    if !world.resources().contains::<UiInputPort>() {
        world.insert_resource(UiInputPort::default());
    }

    let hud = node_index(&world, base, "#hud");
    let email = node_index(&world, base, "#email");
    let email_elem = self::canvas(&world, base).identify(email);
    acacia_ui_mount::try_presentation_focus(
        world.resource_mut::<UiDocumentStore>().get_mut(base).unwrap(),
        None,
        base,
        email_elem,
    )
    .unwrap();

    let send_gamepad_step = |world: &mut World, step: UiInputKeyStep| {
        world.resource_mut::<acacia_events::EngineEventQueue>().clear();
        world.resource_mut::<UiInputPort>().frames = vec![UiInputWindowFrame {
            window: PRIMARY_WINDOW_ID.0,
            scale_factor: 1.0,
            focus_lost: false,
            held_modifiers: acacia_ui_api::UiActionModifiers::EMPTY,
            start: UiInputPointerStep::new(Vec::new()),
            pointer_steps: vec![UiInputPointerStep::new(Vec::new())],
            key_steps: vec![step],
            active_device_kind: UiInputDeviceKind::Gamepad,
            active_scheme: Some("Xbox".to_owned()),
            context_menu_on_press: false,
        }];
        ui_input_system(world);
    };

    // 1. Hardware keyboard Enter must NOT open the gamepad fallback OSK.
    world.resource_mut::<UiInputPort>().frames = vec![UiInputWindowFrame {
        window: PRIMARY_WINDOW_ID.0,
        scale_factor: 1.0,
        focus_lost: false,
        held_modifiers: acacia_ui_api::UiActionModifiers::EMPTY,
        start: UiInputPointerStep::new(Vec::new()),
        pointer_steps: vec![UiInputPointerStep::new(Vec::new())],
        key_steps: vec![UiInputKeyStep {
            submit: true,
            submit_activate: true,
            submit_from_keyboard: true,
            ..Default::default()
        }],
        active_device_kind: UiInputDeviceKind::KeyboardMouse,
        active_scheme: Some("KeyboardMouse".to_owned()),
        context_menu_on_press: false,
    }];
    ui_input_system(&mut world);
    assert!(!world.resource::<UiOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));

    // 2. When native touch OSK is active, gamepad submit skips opening modal fallback OSK.
    world.resource_mut::<UiInputPort>().set_native_touch_osk_active(true);
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            submit: true,
            submit_activate: true,
            ..Default::default()
        },
    );
    assert!(!world.resource::<UiOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    world.resource_mut::<UiInputPort>().set_native_touch_osk_active(false);

    // 3. Gamepad UI/Submit opens modal OSK with Email layout, pushing onto UiScreenStack & updating inset.
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            submit: true,
            submit_activate: true,
            ..Default::default()
        },
    );
    assert!(world.resource::<UiOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(
        world.resource::<UiOnScreenKeyboard>().active_purpose(PRIMARY_WINDOW_ID),
        Some(UiTextInputPurpose::Email)
    );
    assert_eq!(world.resource::<UiScreenStack>().depth(PRIMARY_WINDOW_ID), 1);
    assert_eq!(
        world.resource::<UiKeyboardInsets>().0.get(&PRIMARY_WINDOW_ID).copied(),
        Some(crate::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );

    // CSS env(keyboard-inset-bottom) updates #hud padding_bottom when frame context + restyle/style run!
    ui_frame_context_system(&mut world);
    ui_css_restyle_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        self::canvas(&world, base).style(hud).padding.bottom,
        acacia_ui_style::LengthPercentage::Px(crate::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );

    let osk_canvas = world
        .resource::<UiOnScreenKeyboard>()
        .active_canvas(PRIMARY_WINDOW_ID)
        .expect("OSK canvas spawned");
    assert!(
        self::canvas(&world, osk_canvas)
            .dom()
            .nodes
            .iter()
            .enumerate()
            .any(|(i, _)| self::canvas(&world, osk_canvas).view().value(i as u32, "acacia-osk-key") == Some("char:@")),
        "email layout exposes '@' key"
    );

    // 4. UI/Navigate Right + UI/Submit activates 'w' on the OSK layout.
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            navigation: Some(UiFocusDirection::Right),
            ..Default::default()
        },
    );
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            submit: true,
            submit_activate: true,
            ..Default::default()
        },
    );
    assert_eq!(
        world.resource::<UiOnScreenKeyboard>().active_draft(PRIMARY_WINDOW_ID),
        Some("aw")
    );

    // Navigate Down to row 1 then Right to col 9 ('@') or invoke directly via key path & shift/symbols test.
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:@");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "shift");
    {
        let st = self::canvas(&world, osk_canvas);
        let q_upper = (0..st.node_count()).any(|i| {
            st.view().value(i as u32, "acacia-osk-key") == Some("char:Q")
                && st.direct_text_content(i as u32).as_deref() == Some("Q")
        });
        assert!(q_upper, "shift updates alpha slot keys and labels to uppercase");
    }
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:x");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "symbols");
    {
        let st = self::canvas(&world, osk_canvas);
        let first_symbol = (0..st.node_count()).any(|i| {
            st.view().value(i as u32, "acacia-osk-key") == Some("char:1")
                && st.direct_text_content(i as u32).as_deref() == Some("1")
        });
        let toggle_abc = (0..st.node_count()).any(|i| {
            st.view().value(i as u32, "acacia-osk-key") == Some("symbols")
                && st.direct_text_content(i as u32).as_deref() == Some("ABC")
        });
        assert!(first_symbol, "symbols switches alpha slots to symbol bank");
        assert!(toggle_abc, "symbols toggles its own key label to ABC");
    }
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "backspace");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:y");
    assert_eq!(
        world.resource::<UiOnScreenKeyboard>().active_draft(PRIMARY_WINDOW_ID),
        Some("aw@y")
    );

    // Commit via Done key -> writes draft into #email, clears inset & OSK, pops stack, restores focus!
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "done");
    assert!(!world.resource::<UiOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(world.resource::<UiScreenStack>().depth(PRIMARY_WINDOW_ID), 0);
    assert!(!world.resource::<UiKeyboardInsets>().0.contains_key(&PRIMARY_WINDOW_ID));
    assert_eq!(self::canvas(&world, base).direct_text_content(email).as_deref(), Some("aw@y"));
    assert_eq!(focused(&world, base), Some(email));
    assert!(frame_kinds(&world).contains(&(UiEventId::Submit, UiEventPhase::End)));

    ui_frame_context_system(&mut world);
    ui_css_restyle_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        self::canvas(&world, base).style(hud).padding.bottom,
        acacia_ui_style::LengthPercentage::Px(0.0)
    );

    // 5. Open on Password field, type character (draft masked in preview), then Cancel via UI/Cancel!
    let pw = node_index(&world, base, "#pw");
    let pw_elem = self::canvas(&world, base).identify(pw);
    acacia_ui_mount::try_presentation_focus(
        world.resource_mut::<UiDocumentStore>().get_mut(base).unwrap(),
        None,
        base,
        pw_elem,
    )
    .unwrap();
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            submit: true,
            submit_activate: true,
            ..Default::default()
        },
    );
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:z");
    let pw_osk_canvas = world
        .resource::<UiOnScreenKeyboard>()
        .active_canvas(PRIMARY_WINDOW_ID)
        .unwrap();
    let draft_node = node_index(&world, pw_osk_canvas, "#osk-draft");
    assert_eq!(
        self::canvas(&world, pw_osk_canvas).direct_text_content(draft_node).as_deref(),
        Some("*****")
    );
    send_gamepad_step(
        &mut world,
        UiInputKeyStep {
            cancel: true,
            ..Default::default()
        },
    );
    assert!(!world.resource::<UiOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID));
    assert_eq!(self::canvas(&world, base).direct_text_content(pw).as_deref(), Some("init"));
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
        acacia_ui_mount::try_presentation_focus(
            world.resource_mut::<UiDocumentStore>().get_mut(base).unwrap(),
            None,
            base,
            elem,
        )
        .unwrap();
        send_gamepad_step(
            &mut world,
            UiInputKeyStep {
                submit: true,
                submit_activate: true,
                ..Default::default()
            },
        );
        let c = world
            .resource::<UiOnScreenKeyboard>()
            .active_canvas(PRIMARY_WINDOW_ID)
            .unwrap();
        let st = self::canvas(&world, c);
        let has_key = |k: &str| {
            (0..st.node_count()).any(|i| st.view().value(i as u32, "acacia-osk-key") == Some(k))
        };
        assert!(has_key(expected_key), "layout for {selector} must include {expected_key}");
        if let Some(forbidden) = forbidden_key {
            assert!(!has_key(forbidden), "layout for {selector} must not include {forbidden}");
        }
        drop(st);
        crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "cancel");
    }
}
