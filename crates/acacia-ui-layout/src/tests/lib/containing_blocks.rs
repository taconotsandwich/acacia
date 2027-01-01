#[test]
fn static_element_ignores_insets_and_does_not_contain_absolute_child() {
    let mut tree = LayoutTree::new();

    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(300.0),
            ..Default::default()
        }),
        0,
    );

    let mut outer_style = ComputedStyle {
        display: Display::Block,
        position: Position::Relative,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    outer_style.inset.left = LengthPercentageAuto::Px(20.0);
    outer_style.inset.top = LengthPercentageAuto::Px(30.0);
    let outer = tree.add_test_node(computed_to_taffy(&outer_style), 1);

    let mut static_mid_style = ComputedStyle {
        display: Display::Block,
        position: Position::Static,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(80.0),
        ..Default::default()
    };
    static_mid_style.inset.left = LengthPercentageAuto::Px(99.0);
    static_mid_style.inset.top = LengthPercentageAuto::Px(77.0);
    let static_mid = tree.add_test_node(computed_to_taffy(&static_mid_style), 2);

    let mut abs_style = ComputedStyle {
        display: Display::Block,
        position: Position::Absolute,
        width: LengthPercentageAuto::Px(24.0),
        height: LengthPercentageAuto::Px(16.0),
        ..Default::default()
    };
    abs_style.inset.left = LengthPercentageAuto::Px(10.0);
    abs_style.inset.top = LengthPercentageAuto::Px(5.0);
    let abs = tree.add_test_node(computed_to_taffy(&abs_style), 3);

    tree.add_child(root, outer);
    tree.add_child(outer, static_mid);
    tree.add_child(static_mid, abs);
    tree.compute(400.0, 300.0);

    let mid_rect = tree.layout(static_mid);
    assert!(
        mid_rect.x().abs() < 0.01 && mid_rect.y().abs() < 0.01,
        "position: static must ignore insets, got {mid_rect:?}"
    );
    assert_eq!(tree.containing_block(abs), Some(outer));
    let abs_rect = tree.layout(abs);
    assert!(
        (abs_rect.x() - 10.0).abs() < 0.01 && (abs_rect.y() - 5.0).abs() < 0.01,
        "abs should resolve against outer CB, got {abs_rect:?}"
    );
}

#[test]
fn fixed_containing_block_respects_transform_perspective_filter_and_top_layer() {
    let mut tree = LayoutTree::new();

    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(800.0),
            height: LengthPercentageAuto::Px(600.0),
            ..Default::default()
        }),
        0,
    );

    let rel_parent = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            position: Position::Relative,
            width: LengthPercentageAuto::Px(120.0),
            height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        1,
    );

    let mut fixed_style = ComputedStyle {
        display: Display::Block,
        position: Position::Fixed,
        width: LengthPercentageAuto::Percent(50.0),
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    fixed_style.inset.left = LengthPercentageAuto::Px(15.0);
    fixed_style.inset.top = LengthPercentageAuto::Px(12.0);
    let fixed_untrapped = tree.add_test_node(computed_to_taffy(&fixed_style), 2);

    let mut filter_style = ComputedStyle {
        display: Display::Block,
        position: Position::Static,
        width: LengthPercentageAuto::Px(120.0),
        height: LengthPercentageAuto::Px(100.0),
        filter: acacia_ui_style::FilterList::new(vec![acacia_ui_style::FilterOp::Blur(2.0)]),
        ..Default::default()
    };
    assert!(establishes_fixed_containing_block(&filter_style));
    filter_style.backdrop_filter = acacia_ui_style::FilterList::NONE;
    let fx_parent = tree.add_test_node(computed_to_taffy(&filter_style), 3);
    tree.set_establishes_fixed_containing_block(fx_parent, true);

    let fixed_trapped = tree.add_test_node(computed_to_taffy(&fixed_style), 4);
    let top_layer = tree.add_test_node(computed_to_taffy(&fixed_style), 5);
    tree.set_top_layer(top_layer, true);

    tree.add_child(root, rel_parent);
    tree.add_child(rel_parent, fixed_untrapped);
    tree.add_child(root, fx_parent);
    tree.add_child(fx_parent, fixed_trapped);
    tree.add_child(fx_parent, top_layer);
    tree.compute(800.0, 600.0);

    assert_eq!(tree.containing_block(fixed_untrapped), Some(root));
    assert!((tree.layout(fixed_untrapped).width() - 400.0).abs() < 0.01);

    assert_eq!(tree.containing_block(fixed_trapped), Some(fx_parent));
    assert!((tree.layout(fixed_trapped).width() - 60.0).abs() < 0.01);

    assert_eq!(tree.containing_block(top_layer), Some(root));
    assert!((tree.layout(top_layer).width() - 400.0).abs() < 0.01);

    let persp_style = ComputedStyle {
        perspective: acacia_ui_style::transform::Perspective::Distance(300.0),
        ..Default::default()
    };
    assert!(establishes_fixed_containing_block(&persp_style));

    let bd_style = ComputedStyle {
        backdrop_filter: acacia_ui_style::FilterList::new(vec![acacia_ui_style::FilterOp::Blur(4.0)]),
        ..Default::default()
    };
    assert!(establishes_fixed_containing_block(&bd_style));

    let tf_style = ComputedStyle {
        translate: acacia_ui_style::transform::Translate {
            x: LengthPercentage::Px(10.0),
            y: LengthPercentage::Px(0.0),
        },
        ..Default::default()
    };
    assert!(establishes_fixed_containing_block(&tf_style));
}

#[test]
fn hoisted_absolute_child_is_placed_against_containing_block_not_static_parent() {
    let mut tree = LayoutTree::new();

    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(300.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );

    let mut cb_style = ComputedStyle {
        display: Display::Block,
        position: Position::Relative,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    cb_style.inset.left = LengthPercentageAuto::Px(10.4);
    let cb = tree.add_test_node(computed_to_taffy(&cb_style), 1);

    let static_mid = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            margin: Sides {
                left: LengthPercentageAuto::Px(50.3),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            width: LengthPercentageAuto::Px(40.0),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        }),
        2,
    );

    let mut abs_style = ComputedStyle {
        display: Display::Block,
        position: Position::Absolute,
        width: LengthPercentageAuto::Px(20.3),
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    abs_style.inset.left = LengthPercentageAuto::Px(0.4);
    let abs = tree.add_test_node(computed_to_taffy(&abs_style), 3);

    tree.add_child(root, cb);
    tree.add_child(cb, static_mid);
    tree.add_child(static_mid, abs);
    tree.compute(300.0, 200.0);

    let cb_box = tree.layout(cb);
    let abs_box = tree.layout(abs);
    // cb starts at 10.4 and abs 0.4 into it, at 10.8, not 0.4 into its static
    // parent at 60.7; it keeps its 20.3 width.
    assert_eq!(cb_box.x(), 10.4, "the containing block's left");
    assert_eq!(abs_box.x(), 0.4, "abs against its containing block");
    assert_eq!(abs_box.width(), 20.3, "abs width");
}

#[test]
fn top_layer_dialog_with_inset_zero_margin_auto_and_fit_content_centers_around_content() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    tree.set_root(root);

    let dialog_style = ComputedStyle {
        display: Display::Block,
        position: Position::Fixed,
        inset: Sides::all(LengthPercentageAuto::Px(0.0)),
        margin: Sides::all(LengthPercentageAuto::Auto),
        width: LengthPercentageAuto::FitContent,
        height: LengthPercentageAuto::FitContent,
        ..Default::default()
    };
    let dialog = tree.add_test_node(computed_to_taffy(&dialog_style), 1);
    tree.set_top_layer(dialog, true);

    let body = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        }),
        2,
    );

    tree.add_child(root, dialog);
    tree.add_child(dialog, body);
    tree.compute(400.0, 200.0);

    let rect = tree.layout(dialog);
    assert_eq!(rect.width(), 100.0);
    assert_eq!(rect.height(), 40.0);
    assert_eq!(rect.x(), 150.0);
    assert_eq!(rect.y(), 80.0);
}

#[test]
fn non_modal_dialog_centers_inline_at_static_block_position_with_border_and_padding() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    tree.set_root(root);

    let before = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
        1,
    );

    let dialog_style = ComputedStyle {
        display: Display::Block,
        position: Position::Absolute,
        inset: Sides {
            top: LengthPercentageAuto::Auto,
            right: LengthPercentageAuto::Px(0.0),
            bottom: LengthPercentageAuto::Auto,
            left: LengthPercentageAuto::Px(0.0),
        },
        margin: Sides::all(LengthPercentageAuto::Auto),
        width: LengthPercentageAuto::FitContent,
        height: LengthPercentageAuto::FitContent,
        border_width: Sides::all(LengthPercentage::Px(3.0)),
        border_style: Sides::all(BorderStyle::Solid),
        padding: Sides::all(LengthPercentage::Px(16.0)),
        ..Default::default()
    };
    let dialog = tree.add_test_node(computed_to_taffy(&dialog_style), 2);
    tree.set_top_layer(dialog, true);

    let body = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        }),
        3,
    );

    tree.add_child(root, before);
    tree.add_child(root, dialog);
    tree.add_child(dialog, body);
    tree.compute(400.0, 200.0);

    let rect = tree.layout(dialog);
    // Content 100x40 + 32px padding + 6px border = 138x78; centered inline in 400 -> x=131, static y=50.
    assert_eq!(rect.width(), 138.0);
    assert_eq!(rect.height(), 78.0);
    assert_eq!(rect.x(), 131.0);
    assert_eq!(rect.y(), 50.0);
}

#[test]
fn top_layer_modal_dialog_resolves_calc_max_size_against_viewport() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    tree.set_root(root);

    let sheet = acacia_ui_style::parse_stylesheet(
        "dialog { max-width: calc(100% - 6px - 32px); max-height: calc(100% - 6px - 32px); }",
    )
    .unwrap();
    let mut max_w = LengthPercentageAuto::None;
    let mut max_h = LengthPercentageAuto::None;
    for decl in &sheet.rules[0].declarations {
        match decl.parsed() {
            Some(acacia_ui_style::CssProperty::MaxWidth(v)) => max_w = *v,
            Some(acacia_ui_style::CssProperty::MaxHeight(v)) => max_h = *v,
            _ => {}
        }
    }

    let dialog_style = ComputedStyle {
        display: Display::Block,
        position: Position::Fixed,
        inset: Sides::all(LengthPercentageAuto::Px(0.0)),
        margin: Sides::all(LengthPercentageAuto::Auto),
        width: LengthPercentageAuto::FitContent,
        height: LengthPercentageAuto::FitContent,
        max_width: max_w,
        max_height: max_h,
        border_width: Sides::all(LengthPercentage::Px(3.0)),
        border_style: Sides::all(BorderStyle::Solid),
        padding: Sides::all(LengthPercentage::Px(16.0)),
        overflow_x: Overflow::Auto,
        overflow_y: Overflow::Auto,
        ..Default::default()
    };
    let dialog = tree.add_test_node(computed_to_taffy(&dialog_style), 1);
    tree.set_top_layer(dialog, true);

    let big_body = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(600.0),
            height: LengthPercentageAuto::Px(400.0),
            ..Default::default()
        }),
        2,
    );

    tree.add_child(root, dialog);
    tree.add_child(dialog, big_body);
    tree.compute(400.0, 200.0);

    let rect = tree.layout(dialog);
    // Content-box max-size = (400 - 38, 200 - 38) = (362, 162), plus 38px border+padding = 400x200.
    assert_eq!(rect.width(), 400.0);
    assert_eq!(rect.height(), 200.0);
    assert_eq!(rect.x(), 0.0);
    assert_eq!(rect.y(), 0.0);
}
