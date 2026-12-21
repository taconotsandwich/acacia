

#[test]
fn a_changed_font_size_restyles_the_em_lengths_it_decides() {
    let (mut world, mut state) = build_test_state(&font_size_document("10px"), None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let root = state.query_selector(&world, "#root").expect("root");
    let reader = state.query_selector(&world, "#reader").expect("reader");
    let deep = state.query_selector(&world, "#deep").expect("deep");
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0)
    );
    assert!(
        state.style(&world, reader).unit_dependencies.font(),
        "the reader's style depends on the font size it measured against"
    );

    // Say something new for the font size, and dirty only the element that
    // declares it: what the change costs the subtree is what this decides.
    assert_eq!(state.stylesheets.len(), 1);
    state.stylesheets[0] =
        acacia_ui_style::parse_stylesheet(&font_size_css("20px")).expect("test css must parse");
    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    // A value nothing in the document writes, so surviving it proves the
    // element under the pinned font size was never restyled.
    world
        .get_component_mut::<crate::components::UIComputedStyle>(deep)
        .unwrap()
        .computed
        .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.mark_local(&mut world, root, DirtyFlags::STYLE_DIRTY);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "an element whose `em` lengths changed is restyled"
    );
    assert_eq!(
        state.style(&world, deep).width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "a subtree under an element that pins its font size is left alone"
    );
}

#[test]
fn a_changed_root_font_size_restyles_the_rem_lengths_and_nothing_else() {
    let (mut world, mut state) = build_test_state(&root_font_size_document("10px"), None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let root = state.root();
    let reader = state.query_selector(&world, "#reader").expect("reader");
    let bystander = state.query_selector(&world, "#bystander").expect("bystander");
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0)
    );
    assert_eq!(state.style(&world, reader).root_font_size, 10.0);
    assert!(state.style(&world, reader).unit_dependencies.root_font());

    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&root_font_size_css("20px"))
        .expect("test css must parse");
    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    world
        .get_component_mut::<crate::components::UIComputedStyle>(bystander)
        .unwrap()
        .computed
        .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.mark_local(&mut world, root, DirtyFlags::STYLE_DIRTY);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "an element that wrote `rem` is restyled wherever it sits"
    );
    assert_eq!(
        state.style(&world, reader).root_font_size,
        20.0,
        "and holds the root font size its `rem` now stands for"
    );
    assert_eq!(
        state.style(&world, bystander).width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that wrote none is left alone"
    );
}

#[test]
fn a_changed_root_line_height_restyles_the_rlh_lengths_and_nothing_else() {
    // `#pinned` holds its own line height, so the line height the elements
    // under it inherit never changes: only `rlh` can restyle them.
    let css = |height: &str| {
        format!(
            "html {{ line-height: {height}; }} #pinned {{ line-height: 12px; }} \
             #reader {{ width: 2rlh; }} #bystander {{ width: 1px; }}"
        )
    };
    let document = crate::test_support::document(&format!(
        r#"
            <html>
              <head><style>{}</style></head>
              <body>
                <div id="pinned">
                  <div id="reader"></div>
                  <div id="bystander"></div>
                </div>
              </body>
            </html>
        "#,
        css("10px")
    ));
    let (mut world, mut state) = build_test_state(&document, None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let root = state.root();
    let reader = state.query_selector(&world, "#reader").expect("reader");
    let bystander = state.query_selector(&world, "#bystander").expect("bystander");
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0)
    );
    assert!(state.style(&world, reader).unit_dependencies.root_font());

    state.stylesheets[0] = acacia_ui_style::parse_stylesheet(&css("20px")).expect("test css must parse");
    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    world
        .get_component_mut::<crate::components::UIComputedStyle>(bystander)
        .unwrap()
        .computed
        .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    state.mark_local(&mut world, root, DirtyFlags::STYLE_DIRTY);

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(40.0),
        "an element that wrote `rlh` is restyled wherever it sits"
    );
    assert_eq!(
        state.style(&world, reader).root_line_height,
        20.0,
        "and holds the root line height its `rlh` now stands for"
    );
    assert_eq!(
        state.style(&world, bystander).width,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that wrote none is left alone"
    );
}

#[test]
fn new_fonts_restyle_the_ch_and_ex_lengths_and_nothing_else() {
    let document = crate::test_support::document(
        r#"
            <html>
              <head><style>
                #reader { font-size: 20px; width: 2ch; height: 2ex; }
                #bystander { font-size: 20px; width: 2em; }
              </style></head>
              <body>
                <div id="reader"></div>
                <div id="bystander"></div>
              </body>
            </html>
        "#,
    );
    let (mut world, mut state) = build_test_state(&document, None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    let reader = state.query_selector(&world, "#reader").expect("reader");
    let bystander = state.query_selector(&world, "#bystander").expect("bystander");
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(20.0),
        "with no fonts to measure, `ch` is half an em"
    );
    assert!(state.style(&world, reader).unit_dependencies.font_metrics());
    assert!(!state.style(&world, bystander).unit_dependencies.font_metrics());

    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    // A value nothing in the document writes, so surviving it proves the
    // element that measured no font was never restyled.
    world
        .get_component_mut::<crate::components::UIComputedStyle>(bystander)
        .unwrap()
        .computed
        .height = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    let fonts = acacia_text::FontSystem::new().metrics_source();
    crate::systems::style::restyle_font_metric_readers(&mut world, &mut state, &fonts);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);

    // The embedded JetBrains Mono answers for sans-serif: its `0` is 0.6 em
    // wide and its x-height 0.55 em.
    let (zero_advance, x_height): (f32, f32) = (0.6, 0.55);
    assert_eq!(
        state.style(&world, reader).width,
        acacia_ui_style::LengthPercentageAuto::Px(2.0 * 20.0 * zero_advance)
    );
    assert_eq!(
        state.style(&world, reader).height,
        acacia_ui_style::LengthPercentageAuto::Px(2.0 * 20.0 * x_height)
    );
    assert_eq!(
        state.style(&world, bystander).height,
        acacia_ui_style::LengthPercentageAuto::Px(42.0),
        "an element that measured no font is left alone"
    );

    for node in crate::ecs_dom::collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    crate::systems::style::restyle_font_metric_readers(&mut world, &mut state, &fonts);
    assert!(
        !state.any_dirty(&world, DirtyFlags::STYLE_DIRTY),
        "the fonts the styles were measured in restyle nothing"
    );
}
