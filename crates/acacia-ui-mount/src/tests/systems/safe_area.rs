

#[test]
fn an_inset_the_window_reports_is_what_env_is_worth() {
    let mut state = build_test_state(&inset_document(), None);
    resolve_styles_for_canvas(&mut state, covered_surface(44.0, 16.0), 0.0);

    assert_eq!(
        width_of(&state, element(&state, "#top")),
        LengthPercentageAuto::Px(44.0)
    );
    assert_eq!(
        width_of(&state, element(&state, "#left")),
        LengthPercentageAuto::Px(16.0)
    );
    assert_eq!(
        width_of(&state, element(&state, "#fallback")),
        LengthPercentageAuto::Px(7.0),
        "a name this runtime does not report takes what the author wrote for it"
    );
}

#[test]
fn only_the_elements_that_read_an_inset_are_read_again() {
    let mut state = build_test_state(&inset_document(), None);
    resolve_styles_for_canvas(&mut state, covered_surface(44.0, 16.0), 0.0);

    let top = element(&state, "#top");
    let fallback = element(&state, "#fallback");
    let fixed = element(&state, "#fixed");
    poison(&mut state, &[top, fallback, fixed]);
    resolve_styles_for_canvas(&mut state, covered_surface(0.0, 16.0), 0.0);

    assert_eq!(
        width_of(&state, top),
        LengthPercentageAuto::Px(0.0),
        "an element that read an inset is read again when any of them moves"
    );
    assert_eq!(
        width_of(&state, fallback),
        LengthPercentageAuto::Px(42.0),
        "a value that only took a fallback cannot have changed"
    );
    assert_eq!(
        width_of(&state, fixed),
        LengthPercentageAuto::Px(42.0),
        "and neither can one that asked the surface nothing"
    );
}

#[test]
fn a_window_that_reports_the_same_insets_reads_nothing_again() {
    let mut state = build_test_state(&inset_document(), None);
    resolve_styles_for_canvas(&mut state, covered_surface(44.0, 16.0), 0.0);

    let top = element(&state, "#top");
    poison(&mut state, &[top]);
    resolve_styles_for_canvas(&mut state, covered_surface(44.0, 16.0), 0.0);

    assert_eq!(
        width_of(&state, top),
        LengthPercentageAuto::Px(42.0),
        "a surface that moved in no way costs the document nothing"
    );
}

#[test]
fn an_inset_is_read_in_the_layout_pixels_the_document_is_measured_in() {
    let markup = r#"<html><head><style>
        #top { width: env(safe-area-inset-top); }
        </style></head><body><div id="top"></div></body></html>"#;

    let (mut world, entity) = input_canvas_scaled(markup, 800, 800, 2.0);
    world.insert_resource(notched_window(800, 800, 2.0, 88.0));
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    let top = node_index(&world, entity, "#top");
    assert_eq!(
        canvas(&world, entity).nodes[top as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Px(44.0),
        "the backend reports physical pixels, like every other window measurement"
    );
}

#[test]
fn a_rule_under_a_safe_area_condition_reaches_the_document() {
    let markup = r#"<html><head><style>
        #notched { width: 1px; }
        @media (min-safe-area-inset-top: 20px) { #notched { width: 30px; } }
        </style></head><body><div id="notched"></div></body></html>"#;

    let (mut world, entity) = input_canvas(markup, 400, 400);
    let notched = node_index(&world, entity, "#notched");
    assert_eq!(
        canvas(&world, entity).nodes[notched as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Px(1.0),
        "a window that says nothing draws over nothing"
    );

    world.insert_resource(notched_window(400, 400, 1.0, 44.0));
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    assert_eq!(
        canvas(&world, entity).nodes[notched as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Px(30.0)
    );
}

#[test]
fn only_the_canvases_on_the_window_that_moved_are_restyled() {
    let second = acacia_window::WindowId(1);
    let doc = inset_document();
    let mut world = World::new();
    let mut windows = acacia_window::Windows::from_primary(WindowState {
        width: 800,
        height: 600,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: second,
        width: 800,
        height: 600,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());

    let on_primary = world.spawn();
    let on_second = world.spawn();
    {
        let store = world.resource_mut::<UiDocumentStore>();
        store.insert(on_primary, canvas_on_window(&doc, PRIMARY_WINDOW_ID));
        store.insert(on_second, canvas_on_window(&doc, second));
    }
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    // Only the second window grows a notch.
    let top = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        element(store.get(on_primary).unwrap(), "#top")
    };
    {
        let store = world.resource_mut::<UiDocumentStore>();
        poison(store.get_mut(on_primary).unwrap(), &[top]);
        poison(store.get_mut(on_second).unwrap(), &[top]);
    }
    world
        .resource_mut::<acacia_window::Windows>()
        .get_mut(second)
        .expect("the second window is known")
        .safe_area = acacia_window::WindowSafeArea {
        top: 44.0,
        ..acacia_window::WindowSafeArea::NONE
    };
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    assert_eq!(
        width_of(store.get(on_second).unwrap(), top),
        LengthPercentageAuto::Px(44.0),
        "the canvas on the window that grew a notch reads the inset again"
    );
    assert_eq!(
        width_of(store.get(on_primary).unwrap(), top),
        LengthPercentageAuto::Px(42.0),
        "the canvas on the window that did not move is left alone"
    );
}

#[test]
fn keyboard_inset_restyle_only_touches_windows_whose_inset_changed() {
    let doc = crate::test_support::document(
        r#"<html><head><style>
            #kb { width: env(keyboard-inset-bottom, 12px); height: 20px; }
            #fixed { width: 50px; height: 20px; }
        </style></head><body><div id="kb"></div><div id="fixed"></div></body></html>"#,
    );
    let mut world = World::new();
    let second = WindowId(99);
    let mut windows = acacia_window::Windows::from_primary(WindowState {
        id: PRIMARY_WINDOW_ID,
        width: 800,
        height: 600,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: second,
        width: 800,
        height: 600,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(crate::screen_flow::UiKeyboardInsets::default());
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());

    let on_primary = world.spawn();
    let on_second = world.spawn();
    {
        let store = world.resource_mut::<UiDocumentStore>();
        store.insert(on_primary, canvas_on_window(&doc, PRIMARY_WINDOW_ID));
        store.insert(on_second, canvas_on_window(&doc, second));
    }
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    let kb = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        element(store.get(on_primary).unwrap(), "#kb")
    };
    let fixed = {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        element(store.get(on_primary).unwrap(), "#fixed")
    };
    assert_eq!(
        width_of(world.resource::<UiDocumentStore>().get(on_primary).unwrap(), kb),
        LengthPercentageAuto::Px(0.0)
    );
    assert_eq!(
        width_of(world.resource::<UiDocumentStore>().get(on_second).unwrap(), kb),
        LengthPercentageAuto::Px(0.0)
    );

    {
        let store = world.resource_mut::<UiDocumentStore>();
        poison(store.get_mut(on_primary).unwrap(), &[kb, fixed]);
        poison(store.get_mut(on_second).unwrap(), &[kb, fixed]);
    }
    world
        .resource_mut::<crate::screen_flow::UiKeyboardInsets>()
        .0
        .insert(second, 220.0);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    let store = world.get_resource::<UiDocumentStore>().unwrap();
    assert_eq!(
        width_of(store.get(on_second).unwrap(), kb),
        LengthPercentageAuto::Px(220.0),
        "window with active keyboard inset must resolve env(keyboard-inset-bottom)"
    );
    assert_eq!(
        width_of(store.get(on_primary).unwrap(), kb),
        LengthPercentageAuto::Px(42.0),
        "untouched primary window keeps poisoned width without spurious restyle"
    );
    assert_eq!(
        width_of(store.get(on_second).unwrap(), fixed),
        LengthPercentageAuto::Px(42.0),
        "sibling element not reading env(keyboard-inset-bottom) is not unnecessarily restyled"
    );
}
