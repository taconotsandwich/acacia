// -----------------------------------------------------------------------
// Authored media conditions: a rule written under `@media` reaches an element
// only on the surfaces that answer its condition, and a surface that moved
// reads back only what the conditions it flipped decide.
// -----------------------------------------------------------------------

/// A document whose rules differ in what they are written for: one condition
/// reads the viewport, one reads how the reader points, one reads the display,
/// and two rules are written outside every block.
///
/// A document reaches the runtime as compiled bytes, so every test here also
/// says that a condition survives the compiler and is read back the same.
fn conditional_document() -> crate::CompiledUiDocument {
    crate::tests::document(
        r#"
            <html>
              <head><style>
                #responsive { width: 10px; }
                #fixed { width: 1px; }
                @media (min-width: 600px) { #responsive { width: 20px; } }
                @media (pointer: coarse) { #touch { width: 30px; } }
                @media (min-resolution: 2dppx) { #dense { width: 40px; } }
              </style></head>
              <body>
                <div id="responsive"></div>
                <div id="touch"></div>
                <div id="dense"></div>
                <div id="fixed"></div>
              </body>
            </html>
        "#,
    )
}

fn element(state: &MountedUiInstance, selector: &str) -> u32 {
    state
        .dom()
        .query_selector(selector)
        .unwrap_or_else(|| panic!("selector {selector} should resolve"))
}

#[test]
pub(super) fn a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it() {
    let mut state = build_test_state(&conditional_document(), None);
    let responsive = element(&state, "#responsive");

    resolve_styles_for_canvas(&mut state, surface(800.0, 600.0), 0.0);
    assert_eq!(width_of(&state, responsive), LengthPercentageAuto::Px(20.0));

    resolve_styles_for_canvas(&mut state, surface(400.0, 600.0), 0.0);
    assert_eq!(
        width_of(&state, responsive),
        LengthPercentageAuto::Px(10.0),
        "the rule outside the block is what is left when the condition stops holding"
    );
}

#[test]
fn only_the_elements_a_flipped_rule_matches_are_read_again() {
    let mut state = build_test_state(&conditional_document(), None);
    resolve_styles_for_canvas(&mut state, surface(800.0, 600.0), 0.0);

    let responsive = element(&state, "#responsive");
    let touch = element(&state, "#touch");
    let fixed = element(&state, "#fixed");
    poison(&mut state, &[responsive, touch, fixed]);
    resolve_styles_for_canvas(&mut state, surface(400.0, 600.0), 0.0);

    assert_eq!(
        width_of(&state, responsive),
        LengthPercentageAuto::Px(10.0),
        "the element a flipped rule matches is read again"
    );
    assert_eq!(
        width_of(&state, touch),
        LengthPercentageAuto::Px(42.0),
        "an element whose condition reads a fact that did not move is left alone"
    );
    assert_eq!(
        width_of(&state, fixed),
        LengthPercentageAuto::Px(42.0),
        "and so is one no condition names"
    );
}

#[test]
fn a_surface_that_flips_no_condition_reads_nothing_again() {
    let mut state = build_test_state(&conditional_document(), None);
    resolve_styles_for_canvas(&mut state, surface(800.0, 600.0), 0.0);

    let responsive = element(&state, "#responsive");
    poison(&mut state, &[responsive]);
    resolve_styles_for_canvas(&mut state, surface(1000.0, 600.0), 0.0);

    assert_eq!(
        width_of(&state, responsive),
        LengthPercentageAuto::Px(42.0),
        "a viewport that stayed on the same side of every bound costs the document nothing"
    );
}

#[test]
fn a_preference_the_window_does_not_report_decides_a_condition() {
    let mut state = build_test_state(&conditional_document(), None);
    let touch = element(&state, "#touch");
    let coarse = MediaEnvironment {
        pointer: acacia_ui_style::PointerKind::Coarse,
        ..surface(400.0, 600.0)
    };

    resolve_styles_for_canvas(&mut state, surface(400.0, 600.0), 0.0);
    assert_eq!(
        width_of(&state, touch),
        LengthPercentageAuto::Auto,
        "a fine pointer is what a surface that says nothing reports"
    );

    resolve_styles_for_canvas(&mut state, coarse, 0.0);
    assert_eq!(width_of(&state, touch), LengthPercentageAuto::Px(30.0));
}

#[test]
fn the_window_says_what_resolution_a_condition_reads() {
    let markup = r#"<html><head><style>
        @media (min-resolution: 2dppx) { #dense { width: 40px; } }
        </style></head><body><div id="dense"></div></body></html>"#;

    let (world, entity) = input_canvas_scaled(markup, 400, 400, 1.0);
    let dense = node_index(&world, entity, "#dense");
    assert_eq!(
        canvas(&world, entity).nodes[dense as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Auto
    );

    let (world, entity) = input_canvas_scaled(markup, 800, 800, 2.0);
    let dense = node_index(&world, entity, "#dense");
    assert_eq!(
        canvas(&world, entity).nodes[dense as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Px(40.0),
        "a window that draws two physical pixels per layout pixel answers `2dppx`"
    );
}

#[test]
fn the_pointer_the_application_reports_reaches_the_cascade() {
    let markup = r#"<html><head><style>
        @media (pointer: coarse) { #touch { width: 30px; } }
        </style></head><body><div id="touch"></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 400);
    let touch = node_index(&world, entity, "#touch");

    world.insert_resource(crate::UiMediaPreferences {
        pointer: acacia_ui_style::PointerKind::Coarse,
        ..Default::default()
    });
    ui_style_resolution_system(&mut world);

    assert_eq!(
        canvas(&world, entity).nodes[touch as usize]
            .computed_style
            .width,
        LengthPercentageAuto::Px(30.0),
        "a preference stated after the first frame restyles what it decides"
    );
}
