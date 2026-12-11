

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
    let mut state = build_test_state(&doc, None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    let root = state.dom().query_selector("#root").expect("root");
    let reader = state.dom().query_selector("#reader").expect("reader");
    let bystander = state.dom().query_selector("#bystander").expect("bystander");
    assert_eq!(
        state.style(reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(4.0)
    );
    assert!(
        state
            .style(reader)
            .custom_dependencies
            .reads("--gap"),
        "the reader's style depends on the custom property it read"
    );

    // Say something new for `--gap`, and dirty only the element that declares
    // it: what the change costs its subtree is what this decides.
    assert_eq!(state.stylesheets.len(), 1);
    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&custom_property_css("9px"))
        .expect("test css must parse");
    state.for_each_live_node_mut(|mut node| {
        node.clear_dirty(DirtyFlags::all());
    });
    // A value nothing in the document writes, so surviving it proves the
    // bystander was never restyled.
    state
        .live_node_mut(bystander)
        .unwrap()
        .state_mut()
        .computed_style
        .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state
        .live_node_mut(root)
        .unwrap()
        .state_mut()
        .mark(DirtyFlags::STYLE_DIRTY);

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(9.0),
        "an element that reads a changed custom property is restyled"
    );
    assert_eq!(
        state.style(bystander).width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that reads none of them is left alone"
    );
}
