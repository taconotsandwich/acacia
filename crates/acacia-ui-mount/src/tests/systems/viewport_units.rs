

#[test]
fn a_changed_viewport_width_restyles_the_lengths_that_measured_it() {
    let mut state = build_test_state(&viewport_document(), None);
    resolve_styles_for_canvas(&mut state, surface(800.0, 600.0), 0.0);

    let wide = state.dom().query_selector("#wide").expect("wide");
    let tall = state.dom().query_selector("#tall").expect("tall");
    let shorter = state.dom().query_selector("#shorter").expect("shorter");
    let fixed = state.dom().query_selector("#fixed").expect("fixed");

    assert_eq!(
        width_of(&state, wide),
        acacia_ui_style::LengthPercentageAuto::Px(400.0)
    );
    assert_eq!(
        state.nodes[tall as usize].computed_style.height,
        acacia_ui_style::LengthPercentageAuto::Px(300.0)
    );
    assert_eq!(
        width_of(&state, shorter),
        acacia_ui_style::LengthPercentageAuto::Px(60.0),
        "600 is the shorter side of this viewport"
    );
    assert!(state.nodes[wide as usize]
        .computed_style
        .unit_dependencies
        .viewport_width());

    // Widen the viewport and mark nothing: what gets read again is the
    // viewport change's own doing.
    poison(&mut state, &[tall, fixed]);
    resolve_styles_for_canvas(&mut state, surface(1000.0, 600.0), 0.0);

    assert_eq!(
        width_of(&state, wide),
        acacia_ui_style::LengthPercentageAuto::Px(500.0),
        "an element that measured the width is restyled"
    );
    assert_eq!(
        width_of(&state, shorter),
        acacia_ui_style::LengthPercentageAuto::Px(60.0),
        "the shorter side is still the height, but the element was asked again"
    );
    assert_eq!(
        width_of(&state, tall),
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that measured only the other axis is left alone"
    );
    assert_eq!(
        width_of(&state, fixed),
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "and so is one that measured neither"
    );
}

#[test]
fn a_changed_viewport_height_leaves_the_width_readers_alone() {
    let mut state = build_test_state(&viewport_document(), None);
    resolve_styles_for_canvas(&mut state, surface(800.0, 600.0), 0.0);

    let wide = state.dom().query_selector("#wide").expect("wide");
    let tall = state.dom().query_selector("#tall").expect("tall");
    let shorter = state.dom().query_selector("#shorter").expect("shorter");

    poison(&mut state, &[wide]);
    resolve_styles_for_canvas(&mut state, surface(800.0, 400.0), 0.0);

    assert_eq!(
        state.nodes[tall as usize].computed_style.height,
        acacia_ui_style::LengthPercentageAuto::Px(200.0),
        "an element that measured the height is restyled"
    );
    assert_eq!(
        width_of(&state, shorter),
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "the height became the shorter side, and `vmin` is worth it"
    );
    assert_eq!(
        width_of(&state, wide),
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that measured only the width is left alone"
    );
}

#[test]
fn a_viewport_that_says_the_same_thing_restyles_nothing() {
    let media = surface(800.0, 600.0);
    let mut state = build_test_state(&viewport_document(), None);
    resolve_styles_for_canvas(&mut state, media, 0.0);

    let wide = state.dom().query_selector("#wide").expect("wide");
    let shorter = state.dom().query_selector("#shorter").expect("shorter");

    poison(&mut state, &[wide, shorter]);
    resolve_styles_for_canvas(&mut state, media, 0.0);

    assert_eq!(
        width_of(&state, wide),
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "a viewport that did not move costs the document nothing"
    );
    assert_eq!(
        width_of(&state, shorter),
        acacia_ui_style::LengthPercentageAuto::Px(42.0)
    );
}
