

#[test]
pub(super) fn a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it() {
    crate::test_support::systems::a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it();
}

#[test]
fn only_the_elements_a_flipped_rule_matches_are_read_again() {
    let (mut world, mut state) = build_test_state(&conditional_document(), None);
    resolve_styles_for_canvas(&mut world, &mut state, surface(800.0, 600.0), 0.0);

    let responsive = element(&world, &state, "#responsive");
    let touch = element(&world, &state, "#touch");
    let fixed = element(&world, &state, "#fixed");
    poison(&mut world, &mut state, &[responsive, touch, fixed]);
    resolve_styles_for_canvas(&mut world, &mut state, surface(400.0, 600.0), 0.0);

    assert_eq!(
        width_of(&world, &state, responsive),
        LengthPercentageAuto::Px(10.0),
        "the element a flipped rule matches is read again"
    );
    assert_eq!(
        width_of(&world, &state, touch),
        LengthPercentageAuto::Px(42.0),
        "an element whose condition reads a fact that did not move is left alone"
    );
    assert_eq!(
        width_of(&world, &state, fixed),
        LengthPercentageAuto::Px(42.0),
        "and so is one no condition names"
    );
}

#[test]
fn a_surface_that_flips_no_condition_reads_nothing_again() {
    let (mut world, mut state) = build_test_state(&conditional_document(), None);
    resolve_styles_for_canvas(&mut world, &mut state, surface(800.0, 600.0), 0.0);

    let responsive = element(&world, &state, "#responsive");
    poison(&mut world, &mut state, &[responsive]);
    resolve_styles_for_canvas(&mut world, &mut state, surface(1000.0, 600.0), 0.0);

    assert_eq!(
        width_of(&world, &state, responsive),
        LengthPercentageAuto::Px(42.0),
        "a viewport that stayed on the same side of every bound costs the document nothing"
    );
}

#[test]
fn a_preference_the_window_does_not_report_decides_a_condition() {
    let (mut world, mut state) = build_test_state(&conditional_document(), None);
    let touch = element(&world, &state, "#touch");
    let coarse = MediaEnvironment {
        pointer: acacia_ui_style::PointerPrecision::Coarse,
        ..surface(400.0, 600.0)
    };

    resolve_styles_for_canvas(&mut world, &mut state, surface(400.0, 600.0), 0.0);
    assert_eq!(
        width_of(&world, &state, touch),
        LengthPercentageAuto::Auto,
        "a fine pointer is what a surface that says nothing reports"
    );

    resolve_styles_for_canvas(&mut world, &mut state, coarse, 0.0);
    assert_eq!(width_of(&world, &state, touch), LengthPercentageAuto::Px(30.0));
}

#[test]
fn the_window_says_what_resolution_a_condition_reads() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        @media (min-resolution: 2dppx) { #dense { width: 40px; } }
        </style></head><body><div id="dense"></div></body></html>"#;

    let (world, entity) = input_canvas_scaled(markup, 400, 400, 1.0);
    let dense = node_index(&world, entity, "#dense");
    assert_eq!(
        canvas(&world, entity).style(&world, dense).width,
        LengthPercentageAuto::Auto
    );

    let (world, entity) = input_canvas_scaled(markup, 800, 800, 2.0);
    let dense = node_index(&world, entity, "#dense");
    assert_eq!(
        canvas(&world, entity).style(&world, dense).width,
        LengthPercentageAuto::Px(40.0),
        "a window that draws two physical pixels per layout pixel answers `2dppx`"
    );
}

#[test]
fn the_pointer_the_application_reports_reaches_the_cascade() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        @media (pointer: coarse) { #touch { width: 30px; } }
        </style></head><body><div id="touch"></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 400);
    let touch = node_index(&world, entity, "#touch");

    let mut preferences = crate::UIMediaPreferences::default();
    let state = crate::engine::UIMediaPreferencesState::of_mut(&mut preferences);
    state.pointer = acacia_ui_style::PointerPrecision::Coarse;
    world.insert_resource(preferences);
    ui_style_resolution_system(&mut world);

    assert_eq!(
        canvas(&world, entity).style(&world, touch).width,
        LengthPercentageAuto::Px(30.0),
        "a preference stated after the first frame restyles what it decides"
    );
}

#[test]
fn color_scheme_preference_reaches_the_cascade_and_restyles_on_change() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        #panel { width: 10px; }
        @media (prefers-color-scheme: dark) { #panel { width: 50px; } }
        </style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 400);
    let panel = node_index(&world, entity, "#panel");
    assert_eq!(
        canvas(&world, entity).style(&world, panel).width,
        LengthPercentageAuto::Px(10.0)
    );

    let mut preferences = crate::UIMediaPreferences::default();
    let state = crate::engine::UIMediaPreferencesState::of_mut(&mut preferences);
    state.color_scheme = acacia_ui_style::ColorScheme::Dark;
    world.insert_resource(preferences);
    ui_style_resolution_system(&mut world);

    assert_eq!(
        canvas(&world, entity).style(&world, panel).width,
        LengthPercentageAuto::Px(50.0)
    );
}

#[test]
fn window_theme_drives_prefers_color_scheme_and_restyles_on_change() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        #panel { width: 10px; }
        @media (prefers-color-scheme: dark) { #panel { width: 50px; } }
        </style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 400);
    let panel = node_index(&world, entity, "#panel");

    world.resource_mut::<acacia_window::WindowState>().theme = acacia_window::WindowTheme::Dark;
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        canvas(&world, entity).style(&world, panel).width,
        LengthPercentageAuto::Px(50.0)
    );

    world.resource_mut::<acacia_window::WindowState>().theme = acacia_window::WindowTheme::Light;
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        canvas(&world, entity).style(&world, panel).width,
        LengthPercentageAuto::Px(10.0)
    );

    world.remove_resource::<acacia_window::WindowState>();
    world.remove_resource::<acacia_window::Windows>();
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    assert_eq!(
        canvas(&world, entity).style(&world, panel).width,
        LengthPercentageAuto::Px(10.0)
    );
}

#[test]
fn each_window_answers_prefers_color_scheme_from_its_own_theme() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        #panel { width: 10px; }
        @media (prefers-color-scheme: dark) { #panel { width: 50px; } }
        </style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, primary_entity) = input_canvas(markup, 400, 400);
    let second_window = acacia_core::engine::window_id_from_raw(7);
    let doc = crate::test_support::document(markup);
    let mut config = UICanvasBuildConfig::from_state(world.resource::<UIDocumentStore>().get(primary_entity).unwrap());
    config.target_window = second_window;
    let second_entity = world.spawn();
    let second_state = build_canvas_state_from_doc(&mut world, second_entity, &doc, None, config);
    world
        .resource_mut::<UIDocumentStore>()
        .insert(second_entity, second_state);

    let mut windows = acacia_window::Windows::default();
    windows.primary_mut().unwrap().theme = acacia_window::WindowTheme::Dark;
    windows.states.insert(
        second_window,
        acacia_window::WindowState {
            id: second_window,
            width: 400,
            height: 400,
            theme: acacia_window::WindowTheme::Light,
            ..Default::default()
        },
    );
    world.insert_resource(windows);
    world.resource_mut::<acacia_window::WindowState>().theme = acacia_window::WindowTheme::Dark;

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);

    let primary_panel = node_index(&world, primary_entity, "#panel");
    let second_panel = node_index(&world, second_entity, "#panel");
    assert_eq!(
        canvas(&world, primary_entity).style(&world, primary_panel).width,
        LengthPercentageAuto::Px(50.0)
    );
    assert_eq!(
        canvas(&world, second_entity).style(&world, second_panel).width,
        LengthPercentageAuto::Px(10.0)
    );
}
