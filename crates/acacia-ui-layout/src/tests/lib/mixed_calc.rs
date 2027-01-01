fn apply_inline_css(style: &mut ComputedStyle, css: &str) {
    use acacia_ui_style::CustomProperties;
    use acacia_ui_style::parser::parse_inline_style;
    use acacia_ui_style::units;

    for decl in parse_inline_style(css) {
        decl.value
            .apply_to_style(&CustomProperties::none(), &units::Context::default(), style)
            .unwrap();
    }
}

#[test]
fn mixed_calc_flex_row_and_column_flex_basis() {
    let mut tree = LayoutTree::new();

    let mut col_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let mut item_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(50.0),
        height: LengthPercentageAuto::Px(10.0),
        ..Default::default()
    };
    apply_inline_css(&mut item_style, "flex-basis: calc(50% - 20px);");

    let col = tree.add_test_node(computed_to_taffy(&col_style), 0);
    let col_item = tree.add_test_node(computed_to_taffy(&item_style), 1);
    tree.add_child(col, col_item);
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).height() - 80.0).abs() < 0.01);

    col_style.flex_direction = FlexDirection::Row;
    tree.set_style(col, computed_to_taffy(&col_style));
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).width() - 130.0).abs() < 0.01);

    // Column container with auto height has an indefinite main axis: calc(% - px) flex-basis becomes auto.
    col_style.flex_direction = FlexDirection::Column;
    col_style.height = LengthPercentageAuto::Auto;
    tree.set_style(col, computed_to_taffy(&col_style));
    item_style.height = LengthPercentageAuto::Px(24.0);
    tree.set_style(col_item, computed_to_taffy(&item_style));
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).height() - 24.0).abs() < 0.01);
}

#[test]
fn mixed_calc_auto_width_block_uses_definite_available_width() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            ..Default::default()
        }),
        0,
    );
    let block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            margin: Sides {
                left: LengthPercentageAuto::Px(20.0),
                right: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        1,
    );
    let mut child_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(16.0),
        ..Default::default()
    };
    apply_inline_css(&mut child_style, "width: calc(50% - 10px);");
    let child = tree.add_test_node(computed_to_taffy(&child_style), 2);
    tree.add_child(root, block);
    tree.add_child(block, child);
    tree.compute(400.0, 300.0);

    // Block inner width = 400 - 20 - 20 = 360 -> 50% - 10 = 170.
    assert!((tree.layout(child).width() - 170.0).abs() < 0.01);
}

#[test]
fn mixed_calc_grid_fit_content_and_gap() {
    let mut tree = LayoutTree::new();
    let mut grid_style = ComputedStyle {
        display: Display::Grid,
        align_content: AlignContent::Start,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(400.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    apply_inline_css(
        &mut grid_style,
        "column-gap: calc(10% + 10px); row-gap: calc(25% - 10px); \
         grid-template-columns: fit-content(calc(50% - 50px)) 1fr;",
    );
    let grid = tree.add_test_node(computed_to_taffy(&grid_style), 0);

    // Flex wrapper holding two 110px boxes -> min-content = 110px, max-content = 220px,
    // clamped by fit-content(150px) to 150px.
    let c1 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            flex_wrap: FlexWrap::Wrap,
            ..Default::default()
        }),
        1,
    );
    for idx in 0..2 {
        let piece = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(110.0),
                height: LengthPercentageAuto::Px(10.0),
                ..Default::default()
            }),
            2 + idx,
        );
        tree.add_child(c1, piece);
    }
    let c2 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        4,
    );
    let r2 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(40.0),
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        5,
    );
    tree.set_children(grid, &[c1, c2, r2]);
    tree.compute(800.0, 600.0);

    assert!(
        (tree.layout(c1).width() - 150.0).abs() < 0.01,
        "c1={:?}",
        tree.layout(c1)
    );
    assert!((tree.layout(c2).x() - 200.0).abs() < 0.01, "c2={:?}", tree.layout(c2));
    assert!((tree.layout(r2).y() - 60.0).abs() < 0.01, "r2={:?}", tree.layout(r2));
}

#[test]
fn mixed_calc_oof_absolute_uses_containing_block_positioning_area() {
    let mut tree = LayoutTree::new();
    let parent = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            position: Position::Relative,
            box_sizing: BoxSizing::BorderBox,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    let mut abs_style = ComputedStyle {
        position: Position::Absolute,
        ..Default::default()
    };
    apply_inline_css(
        &mut abs_style,
        "left: calc(10% + 10px); top: calc(25% + 5px); \
         width: calc(50% - 40px); height: calc(50% - 20px);",
    );
    let abs = tree.add_test_node(computed_to_taffy(&abs_style), 1);
    tree.add_child(parent, abs);
    tree.compute(800.0, 600.0);

    let r = tree.layout(abs);
    assert!((r.x() - 50.0).abs() < 0.01, "x={}", r.x());
    assert!((r.y() - 55.0).abs() < 0.01, "y={}", r.y());
    assert!((r.width() - 160.0).abs() < 0.01, "width={}", r.width());
    assert!((r.height() - 80.0).abs() < 0.01, "height={}", r.height());
}
