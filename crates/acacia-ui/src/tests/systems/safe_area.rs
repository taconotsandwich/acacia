// -----------------------------------------------------------------------
// Safe-area environment values: what the platform draws over the window a
// canvas is on reaches that canvas's declarations, and a window that reports
// different insets restyles only what read them.
// -----------------------------------------------------------------------

/// A document whose elements each read a different edge, or none.
fn inset_document() -> crate::document::UIDocument {
    crate::tests::document(
        r#"
            <html>
              <head><style>
                #top { width: env(safe-area-inset-top); }
                #left { width: env(safe-area-inset-left); }
                #fallback { width: env(titlebar-area-height, 7px); }
                #fixed { width: 1px; }
              </style></head>
              <body>
                <div id="top"></div>
                <div id="left"></div>
                <div id="fallback"></div>
                <div id="fixed"></div>
              </body>
            </html>
        "#,
    )
}

/// A 800 by 600 surface with a notch `top` deep and a side bar `left` wide.
fn covered_surface(top: f32, left: f32) -> MediaEnvironment {
    MediaEnvironment {
        safe_area: acacia_ui_style::SafeArea {
            top,
            left,
            ..acacia_ui_style::SafeArea::ZERO
        },
        ..surface(800.0, 600.0)
    }
}

/// A window `width` by `height` physical pixels, drawn at `scale_factor`, with
/// a notch `top` physical pixels deep.
fn notched_window(width: u32, height: u32, scale_factor: f64, top: f32) -> WindowState {
    WindowState {
        width,
        height,
        scale_factor,
        safe_area: acacia_window::WindowSafeArea {
            top,
            ..acacia_window::WindowSafeArea::NONE
        },
        ..WindowState::default()
    }
}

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

/// A canvas built from `doc` and drawn on `window`.
fn canvas_on_window(
    doc: &crate::document::UIDocument,
    window: acacia_window::WindowId,
) -> MountedUiInstance {
    let mut state = build_test_state(doc, None);
    state.target_window = window;
    state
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
        let mut store = world.resource_mut::<UiDocumentStore>();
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
        let mut store = world.resource_mut::<UiDocumentStore>();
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
