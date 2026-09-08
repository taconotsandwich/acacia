// -----------------------------------------------------------------------
// Custom property invalidation: a changed value restyles its readers
// -----------------------------------------------------------------------

/// The stylesheet both passes of the test below use, with `--gap` set to
/// `gap`.
fn custom_property_css(gap: &str) -> String {
    format!(
        "#root {{ --gap: {gap}; }} #reader {{ width: var(--gap); }} #bystander {{ width: 1px; }}"
    )
}

#[test]
fn a_changed_custom_property_restyles_its_readers_and_leaves_the_rest_alone() {
    let doc = crate::tests::document(&format!(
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
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(4.0)
    );
    assert!(
        state.nodes[reader as usize].computed_style
            .custom_dependencies
            .reads("--gap"),
        "the reader's style depends on the custom property it read"
    );

    // Say something new for `--gap`, and dirty only the element that declares
    // it: what the change costs its subtree is what this decides.
    assert_eq!(state.stylesheets.len(), 1);
    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&custom_property_css("9px"))
        .expect("test css must parse");
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    // A value nothing in the document writes, so surviving it proves the
    // bystander was never restyled.
    state.nodes[bystander as usize].computed_style.width =
        acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.nodes[root as usize].dirty |= DirtyFlags::STYLE_DIRTY;

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.nodes[reader as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(9.0),
        "an element that reads a changed custom property is restyled"
    );
    assert_eq!(
        state.nodes[bystander as usize].computed_style.width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that reads none of them is left alone"
    );
}
