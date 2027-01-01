#[test]
fn stretch_sizing_fills_available_space_excluding_margins() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(300.0),
            height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    let child = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Stretch,
            height: LengthPercentageAuto::Px(40.0),
            margin: Sides {
                left: LengthPercentageAuto::Px(20.0),
                right: LengthPercentageAuto::Px(30.0),
                top: LengthPercentageAuto::Px(0.0),
                bottom: LengthPercentageAuto::Px(0.0),
            },
            ..Default::default()
        }),
        1,
    );
    tree.add_child(root, child);
    tree.compute(800.0, 600.0);
    assert!((tree.layout(child).width() - 250.0).abs() < 0.01);
}

#[test]
fn safe_alignment_prevents_start_overflow() {
    let mut tree = LayoutTree::new();
    let safe_root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            justify_content: acacia_ui_style::JustifyContent::SafeCenter,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
        0,
    );
    let wide_safe = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(200.0),
            height: LengthPercentageAuto::Px(20.0),
            flex_shrink: 0.0,
            ..Default::default()
        }),
        1,
    );
    tree.add_child(safe_root, wide_safe);
    tree.compute(800.0, 600.0);
    assert!((tree.layout(wide_safe).x() - 0.0).abs() < 0.01);

    let mut unsafe_tree = LayoutTree::new();
    let unsafe_root = unsafe_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            justify_content: acacia_ui_style::JustifyContent::UnsafeCenter,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
        0,
    );
    let wide_unsafe = unsafe_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(200.0),
            height: LengthPercentageAuto::Px(20.0),
            flex_shrink: 0.0,
            ..Default::default()
        }),
        1,
    );
    unsafe_tree.add_child(unsafe_root, wide_unsafe);
    unsafe_tree.compute(800.0, 600.0);
    assert!((unsafe_tree.layout(wide_unsafe).x() - (-50.0)).abs() < 0.01);
}

#[test]
fn anchored_sizes_override_deferred_width_height_and_margin() {
    let sheet = acacia_ui_style::parse_stylesheet(
        ".x { position: absolute; width: anchor-size(--a width, 40px); \
         height: anchor-size(--a height, 20px); margin-left: anchor-size(--a width, 5px); }",
    )
    .unwrap();
    let mut style = ComputedStyle::default();
    for decl in &sheet.rules[0].declarations {
        let computed = decl
            .value
            .compute(&acacia_ui_style::CustomProperties::default(), &acacia_ui_style::units::Context::default())
            .unwrap();
        acacia_ui_style::property::registry::apply(&mut style, &computed.value);
    }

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
    let positioned = tree.add_test_node(computed_to_taffy(&style), 1);
    tree.add_child(root, positioned);
    tree.compute(400.0, 300.0);
    let fallback = tree.layout(positioned);
    assert!((fallback.width() - 40.0).abs() < 0.01);
    assert!((fallback.height() - 20.0).abs() < 0.01);
    assert!((fallback.x() - 5.0).abs() < 0.01);

    let measured = AnchoredSizes {
        width: Some(taffy::Dimension::length(120.0)),
        height: Some(taffy::Dimension::length(60.0)),
        margin: taffy::Rect {
            left: Some(taffy::LengthPercentageAuto::length(15.0)),
            ..taffy::Rect::default()
        },
        ..AnchoredSizes::default()
    };
    assert!(tree.set_anchored_sizes(positioned, measured));
    tree.compute(400.0, 300.0);
    let after = tree.layout(positioned);
    assert!((after.width() - 120.0).abs() < 0.01);
    assert!((after.height() - 60.0).abs() < 0.01);
    assert!((after.x() - 15.0).abs() < 0.01);
}

#[test]
fn stretch_min_and_max_limits_resolve_against_definite_and_indefinite_parents() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(120.0),
            ..Default::default()
        }),
        0,
    );
    let min_w = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(25.0),
            min_width: LengthPercentageAuto::Stretch,
            height: LengthPercentageAuto::Px(10.0),
            margin: Sides {
                left: LengthPercentageAuto::Auto,
                right: LengthPercentageAuto::Auto,
                top: LengthPercentageAuto::Px(0.0),
                bottom: LengthPercentageAuto::Px(0.0),
            },
            ..Default::default()
        }),
        1,
    );
    let max_h = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(20.0),
            height: LengthPercentageAuto::Px(200.0),
            max_height: LengthPercentageAuto::Stretch,
            ..Default::default()
        }),
        2,
    );
    tree.add_child(root, min_w);
    tree.add_child(root, max_h);
    tree.compute(800.0, 600.0);
    assert!((tree.layout(min_w).width() - 100.0).abs() < 0.01);
    assert!((tree.layout(min_w).x() - 0.0).abs() < 0.01);
    assert!((tree.layout(max_h).height() - 120.0).abs() < 0.01);

    let mut flex_tree = LayoutTree::new();
    let col = flex_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            width: LengthPercentageAuto::Px(200.0),
            min_height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    let item = flex_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            min_height: LengthPercentageAuto::Stretch,
            flex_basis: LengthPercentageAuto::Px(0.0),
            ..Default::default()
        }),
        1,
    );
    let inner = flex_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(20.0),
            height: LengthPercentageAuto::Px(30.0),
            ..Default::default()
        }),
        2,
    );
    flex_tree.add_child(item, inner);
    flex_tree.add_child(col, item);
    flex_tree.compute(800.0, 600.0);
    assert!(
        (flex_tree.layout(item).height() - 0.0).abs() < 0.01,
        "indefinite min-height: stretch on a flex item resolves to 0, not automatic min size"
    );
}

#[test]
fn replaced_leaf_intrinsic_keywords_and_constraints() {
    use crate::computed_to_taffy_for_element;

    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    let mut leaves = Vec::new();
    for (idx, keyword) in [
        LengthPercentageAuto::MinContent,
        LengthPercentageAuto::MaxContent,
        LengthPercentageAuto::FitContent,
    ]
    .into_iter()
    .enumerate()
    {
        let leaf = tree.add_test_node(
            computed_to_taffy_for_element(
                &ComputedStyle {
                    display: Display::Block,
                    width: keyword,
                    height: LengthPercentageAuto::Percent(100.0),
                    ..Default::default()
                },
                true,
            ),
            idx as u32 + 1,
        );
        tree.add_child(root, leaf);
        leaves.push(leaf);
    }
    let stretched_min = tree.add_test_node(
        computed_to_taffy_for_element(
            &ComputedStyle {
                display: Display::Block,
                min_height: LengthPercentageAuto::Stretch,
                ..Default::default()
            },
            true,
        ),
        10,
    );
    tree.add_child(root, stretched_min);

    tree.compute_with_measure(400.0, 100.0, |known, available, node, _, _style| {
        if node == stretched_min {
            return taffy::Size {
                width: known.width.unwrap_or(50.0),
                height: known.height.unwrap_or(50.0),
            };
        }
        // 2:1 natural ratio (20x10): transfer definite height through ratio,
        // and fall back to available width if a definite width leaks through.
        let spec_w = known.width.or_else(|| available.width.into_option());
        let spec_h = known.height.or_else(|| available.height.into_option());
        match (spec_w, spec_h) {
            (Some(w), Some(h)) => taffy::Size { width: w, height: h },
            (Some(w), None) => taffy::Size { width: w, height: w / 2.0 },
            (None, Some(h)) => taffy::Size { width: h * 2.0, height: h },
            (None, None) => taffy::Size {
                width: 20.0,
                height: 10.0,
            },
        }
    });
    for leaf in leaves {
        let rect = tree.layout(leaf);
        assert!((rect.width() - 200.0).abs() < 0.01, "got width {}", rect.width());
        assert!((rect.height() - 100.0).abs() < 0.01, "got height {}", rect.height());
    }
    let rect = tree.layout(stretched_min);
    assert!((rect.width() - 100.0).abs() < 0.01, "got width {}", rect.width());
    assert!((rect.height() - 100.0).abs() < 0.01, "got height {}", rect.height());
}
