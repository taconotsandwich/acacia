/// A box styled `css`, 20 by 10, in a relative 400 by 300 containing block,
/// laid out once.
fn anchored_box(css: &str) -> (LayoutTree, taffy::NodeId) {
    let mut tree = LayoutTree::new();
    let containing = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            position: Position::Relative,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(300.0),
            ..Default::default()
        }),
        0,
    );
    let mut style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(20.0),
        height: LengthPercentageAuto::Px(10.0),
        ..Default::default()
    };
    apply_inline_css(&mut style, css);
    let positioned = tree.add_test_node(computed_to_taffy(&style), 1);
    tree.add_child(containing, positioned);
    tree.set_root(containing);
    tree.compute(800.0, 600.0);
    (tree, positioned)
}

/// `left` measured to `left`, every other side left to its expression.
fn left_measured(left: taffy::LengthPercentageAuto) -> taffy::Rect<Option<taffy::LengthPercentageAuto>> {
    taffy::Rect {
        left: Some(left),
        right: None,
        top: None,
        bottom: None,
    }
}

#[test]
fn an_out_of_flow_box_takes_the_inset_its_anchor_measured() {
    let (mut tree, positioned) = anchored_box("position: absolute; left: anchor(--a right); top: 7px;");
    assert_eq!(
        tree.layout(positioned).x(),
        0.0,
        "with nothing measured and no fallback, left is auto"
    );

    let measured = left_measured(taffy::LengthPercentageAuto::length(120.0));
    assert!(tree.set_anchored_insets(positioned, measured));
    tree.compute(800.0, 600.0);
    assert_eq!(tree.layout(positioned).x(), 120.0);
    assert_eq!(tree.layout(positioned).y(), 7.0, "a side with no anchor() keeps its own length");
    assert!(
        !tree.set_anchored_insets(positioned, measured),
        "the same measure changes nothing"
    );

    assert!(tree.set_anchored_insets(positioned, left_measured(taffy::LengthPercentageAuto::auto())));
    tree.compute(800.0, 600.0);
    assert_eq!(
        tree.layout(positioned).x(),
        0.0,
        "an inset invalid at computed-value time is auto"
    );
}

#[test]
fn an_anchor_with_nothing_measured_is_its_fallback() {
    let (tree, positioned) = anchored_box("position: absolute; left: anchor(--a right, 30px);");
    assert_eq!(tree.layout(positioned).x(), 30.0);
    let (tree, positioned) = anchored_box("position: absolute; left: anchor(--a right, 10%);");
    assert_eq!(
        tree.layout(positioned).x(),
        40.0,
        "a percentage fallback reads the containing block"
    );
    let (tree, positioned) = anchored_box("position: absolute; left: calc(anchor(--a right, 30px) + 5px);");
    assert_eq!(tree.layout(positioned).x(), 35.0);
    let (tree, positioned) = anchored_box("position: absolute; right: anchor(--a left);");
    assert_eq!(
        tree.layout(positioned).x(),
        0.0,
        "right is auto, so the box keeps its static position"
    );
}

#[test]
fn a_box_in_flow_measures_no_anchor() {
    let (mut tree, positioned) = anchored_box("position: relative; left: anchor(--a right, 5px);");
    assert_eq!(tree.layout(positioned).x(), 5.0, "a relative box is its fallback");
    tree.set_anchored_insets(positioned, left_measured(taffy::LengthPercentageAuto::length(120.0)));
    tree.compute(800.0, 600.0);
    assert_eq!(
        tree.layout(positioned).x(),
        5.0,
        "anchor() resolves only for a box out of flow"
    );

    let (tree, positioned) = anchored_box("position: relative; left: anchor(--a right);");
    assert_eq!(tree.layout(positioned).x(), 0.0, "with no fallback, left is auto");
}

#[test]
fn a_restyle_keeps_a_measure_while_its_anchor_expression_stays() {
    let css = "position: absolute; left: anchor(--a right);";
    let (mut tree, positioned) = anchored_box(css);
    tree.set_anchored_insets(positioned, left_measured(taffy::LengthPercentageAuto::length(120.0)));

    let style_for = |css: &str| {
        let mut style = ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(20.0),
            height: LengthPercentageAuto::Px(10.0),
            ..Default::default()
        };
        apply_inline_css(&mut style, css);
        computed_to_taffy(&style)
    };
    tree.set_style(positioned, style_for(&format!("{css} top: 3px;")));
    tree.compute(800.0, 600.0);
    assert_eq!(
        (tree.layout(positioned).x(), tree.layout(positioned).y()),
        (120.0, 3.0),
        "the anchor() is unchanged, so its measure stays"
    );

    tree.set_style(positioned, style_for("position: absolute; left: anchor(--b right);"));
    tree.compute(800.0, 600.0);
    assert_eq!(
        tree.layout(positioned).x(),
        0.0,
        "another anchor() waits for its own measure"
    );

    tree.set_style(positioned, style_for("position: absolute; left: 10px;"));
    assert!(
        !tree.set_anchored_insets(positioned, left_measured(taffy::LengthPercentageAuto::length(120.0))),
        "a side that is no deferred expression takes no measure"
    );
    tree.compute(800.0, 600.0);
    assert_eq!(tree.layout(positioned).x(), 10.0);
}
