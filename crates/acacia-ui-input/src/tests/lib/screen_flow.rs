#[test]
fn screen_stack_routes_cancel_back_navigation_blocks_underlying_canvas_and_restores_focus() {
    use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputKeyStep, UIInputPointerStep, UIInputWindowFrame};
    use acacia_ui_mount::screen_flow::{UIScreenDescriptor, UIScreenStack};

    let base_doc = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 300px; display: flex; flex-direction: column; }
        #base-a, #base-b { width: 200px; height: 40px; }
    </style></head><body>
        <button id="base-a" command="--base_a">A</button>
        <button id="base-b" command="--base_b">B</button>
    </body></html>"#;

    let overlay_doc = acacia_ui_mount::test_support::document(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 300px; display: flex; flex-direction: column; }
        #top-ok, #top-select { width: 200px; height: 40px; }
    </style></head><body>
        <button id="top-ok" autofocus command="--top_ok">OK</button>
        <select id="top-select"><option value="1" selected>One</option><option value="2">Two</option></select>
    </body></html>"#,
    );

    let (mut world, base) = input_canvas(base_doc, 400, 300);
    if !world.resources().contains::<UIInputPort>() {
        world.insert_resource(UIInputPort::default());
    }
    let overlay = world.spawn();
    world
        .resource_mut::<UIDocumentStore>()
        .insert(overlay, build_test_state(&overlay_doc, None));
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    // Focus #base-b on base canvas before pushing modal screen.
    let base_b = node_index(&world, base, "#base-b");
    let base_b_elem = self::canvas(&world, base).identify(base_b);
    acacia_ui_mount::try_presentation_focus(
        world.resource_mut::<UIDocumentStore>().get_mut(base).unwrap(),
        None,
        base,
        base_b_elem,
    )
    .unwrap();
    assert_eq!(focused(&world, base), Some(base_b));

    let mut desc = UIScreenDescriptor::new(overlay);
    desc.modal = true;
    desc.cancel_pops = true;
    desc.name = Some("confirm-dialog".to_owned());
    UIScreenStack::push_screen(&mut world, desc);

    let top_ok = node_index(&world, overlay, "#top-ok");
    assert_eq!(focused(&world, base), None);
    assert_eq!(focused(&world, overlay), Some(top_ok));

    // Underlying base canvas pointer press & click must be blocked by modal screen.
    drive_window_pointer(&mut world, [20.0, 20.0], &["LeftButton"]);
    drive_window_pointer(&mut world, [20.0, 20.0], &[]);
    assert!(
        !frame_kinds(&world).contains(&(UIEventId::Command, UIEventPhase::End)),
        "covered underlying button must not fire Command"
    );

    // Unconsumed UI/Cancel pops the screen back to base and restores #base-b focus!
    let send_step = |world: &mut World, step: UIInputKeyStep| {
        world.resource_mut::<acacia_events::EngineEventQueue>().clear();
        world.resource_mut::<UIInputPort>().frames = vec![UIInputWindowFrame {
            window: PRIMARY_WINDOW_ID.0,
            scale_factor: 1.0,
            focus_lost: false,
            held_modifiers: acacia_ui_api::UIActionModifiers::EMPTY,
            start: UIInputPointerStep::new(Vec::new()),
            pointer_steps: vec![UIInputPointerStep::new(Vec::new())],
            key_steps: vec![step],
            active_device_kind: UIInputDeviceKind::Gamepad,
            active_scheme: Some("Xbox".to_owned()),
        }];
        ui_input_system(world);
    };

    send_step(
        &mut world,
        UIInputKeyStep {
            cancel: true,
            ..Default::default()
        },
    );
    assert_eq!(world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID), 0);
    assert_eq!(focused(&world, base), Some(base_b), "popped screen must restore underlying focus");
    assert_eq!(focused(&world, overlay), None);

    // Push non-cancel-poppable screen: UI/Cancel keeps screen open.
    let mut locked = UIScreenDescriptor::new(overlay);
    locked.cancel_pops = false;
    UIScreenStack::push_screen(&mut world, locked);
    send_step(
        &mut world,
        UIInputKeyStep {
            cancel: true,
            ..Default::default()
        },
    );
    assert_eq!(world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID), 1);
}

#[test]
fn escape_consumes_cancel_only_when_it_clears_a_search_field() {
    use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputKeyStep, UIInputPointerStep, UIInputWindowFrame};
    use acacia_ui_mount::screen_flow::{UIScreenDescriptor, UIScreenStack};

    let base_doc = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 300px; }
    </style></head><body><button id="base">Base</button></body></html>"#;
    let overlay_doc = acacia_ui_mount::test_support::document(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 300px; }
        #search { width: 200px; height: 30px; }
    </style></head><body><input id="search" type="search" value="needle" autofocus></body></html>"#,
    );

    let (mut world, _base) = input_canvas(base_doc, 400, 300);
    if !world.resources().contains::<UIInputPort>() {
        world.insert_resource(UIInputPort::default());
    }
    let overlay = world.spawn();
    world
        .resource_mut::<UIDocumentStore>()
        .insert(overlay, build_test_state(&overlay_doc, None));
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let mut desc = UIScreenDescriptor::new(overlay);
    desc.modal = true;
    desc.cancel_pops = true;
    UIScreenStack::push_screen(&mut world, desc);

    let search = node_index(&world, overlay, "#search");
    assert_eq!(focused(&world, overlay), Some(search));

    let send_cancel = |world: &mut World| {
        world.resource_mut::<acacia_events::EngineEventQueue>().clear();
        world.resource_mut::<UIInputPort>().frames = vec![UIInputWindowFrame {
            window: PRIMARY_WINDOW_ID.0,
            scale_factor: 1.0,
            focus_lost: false,
            held_modifiers: acacia_ui_api::UIActionModifiers::EMPTY,
            start: UIInputPointerStep::new(Vec::new()),
            pointer_steps: vec![UIInputPointerStep::new(Vec::new())],
            key_steps: vec![UIInputKeyStep {
                cancel: true,
                ..Default::default()
            }],
            active_device_kind: UIInputDeviceKind::KeyboardMouse,
            active_scheme: None,
        }];
        ui_input_system(world);
    };

    send_cancel(&mut world);
    assert_eq!(field_text(&world, overlay, search), "");
    assert_eq!(
        world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID),
        1,
        "clearing a non-empty search field consumes Escape"
    );

    send_cancel(&mut world);
    assert_eq!(
        world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID),
        0,
        "an already empty search field lets Escape pop the screen"
    );
}
