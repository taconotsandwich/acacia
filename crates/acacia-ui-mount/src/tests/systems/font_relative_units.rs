

#[test]
fn a_changed_font_size_restyles_the_em_lengths_it_decides() {
    let mut state = build_test_state(&font_size_document("10px"), None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    let root = state.dom().query_selector("#root").expect("root");
    let reader = state.dom().query_selector("#reader").expect("reader");
    let deep = state.dom().query_selector("#deep").expect("deep");
    assert_eq!(
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0)
    );
    assert!(
        state.nodes[reader as usize]
            .computed_style
            .unit_dependencies
            .font(),
        "the reader's style depends on the font size it measured against"
    );

    // Say something new for the font size, and dirty only the element that
    // declares it: what the change costs the subtree is what this decides.
    assert_eq!(state.stylesheets.len(), 1);
    state.stylesheets[0] =
        acacia_ui_style::parse_stylesheet(&font_size_css("20px")).expect("test css must parse");
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    // A value nothing in the document writes, so surviving it proves the
    // element under the pinned font size was never restyled.
    state.nodes[deep as usize].computed_style.width =
        acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.nodes[root as usize].dirty |= DirtyFlags::STYLE_DIRTY;

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "an element whose `em` lengths changed is restyled"
    );
    assert_eq!(
        state.nodes[deep as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "a subtree under an element that pins its font size is left alone"
    );
}

#[test]
fn a_changed_root_font_size_restyles_the_rem_lengths_and_nothing_else() {
    let mut state = build_test_state(&root_font_size_document("10px"), None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    let root = state.dom().root;
    let reader = state.dom().query_selector("#reader").expect("reader");
    let bystander = state.dom().query_selector("#bystander").expect("bystander");
    assert_eq!(
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0)
    );
    assert_eq!(
        state.nodes[reader as usize].computed_style.root_font_size,
        10.0
    );
    assert!(state.nodes[reader as usize]
        .computed_style
        .unit_dependencies
        .root_font());

    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&root_font_size_css("20px"))
        .expect("test css must parse");
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    state.nodes[bystander as usize].computed_style.width =
        acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.nodes[root as usize].dirty |= DirtyFlags::STYLE_DIRTY;

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "an element that wrote `rem` is restyled wherever it sits"
    );
    assert_eq!(
        state.nodes[reader as usize].computed_style.root_font_size, 20.0,
        "and holds the root font size its `rem` now stands for"
    );
    assert_eq!(
        state.nodes[bystander as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that wrote none is left alone"
    );
}
