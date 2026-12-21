

#[test]
fn a_changed_custom_property_restyles_its_readers_and_leaves_the_rest_alone() {
    let doc = crate::test_support::document(&format!(
        r#"
            <html>
              <head><style>{}</style></head>
              <body>
                <div id="root">
                  <div id="reader"></div>
                  <div id="bystander"></div>
                </div>
              </body>
            </html>
        "#,
        custom_property_css("4px")
    ));
    let (mut world, mut state) = build_test_state(&doc, None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let root = state.query_selector(&world, "#root").expect("root");
    let reader = state.query_selector(&world, "#reader").expect("reader");
    let bystander = state.query_selector(&world, "#bystander").expect("bystander");
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(4.0)
    );
    assert!(
        state.style(&world, reader).custom_dependencies.reads("--gap"),
        "the reader's style depends on the custom property it read"
    );

    // Say something new for `--gap`, and dirty only the element that declares
    // it: what the change costs its subtree is what this decides.
    assert_eq!(state.stylesheets.len(), 1);
    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&custom_property_css("9px"))
        .expect("test css must parse");
    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    // A value nothing in the document writes, so surviving it proves the
    // bystander was never restyled.
    world
        .get_component_mut::<crate::components::UIComputedStyle>(bystander)
        .unwrap()
        .computed
        .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.mark_local(&mut world, root, DirtyFlags::STYLE_DIRTY);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(9.0),
        "an element that reads a changed custom property is restyled"
    );
    assert_eq!(
        state.style(&world, bystander).width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that reads none of them is left alone"
    );
}
