// What a laid-out box reports about itself: the border, padding and
// scrollbar gutter the last layout gave it, the content box they leave, the
// box it hangs from and the first baseline it resolved.

fn px_sides(left: f32, right: f32, top: f32, bottom: f32) -> Sides<LengthPercentage> {
    Sides {
        left: LengthPercentage::Px(left),
        right: LengthPercentage::Px(right),
        top: LengthPercentage::Px(top),
        bottom: LengthPercentage::Px(bottom),
    }
}

/// A 200x100 border-box scroller with a stable gutter and a different border
/// width and padding on each side.
fn framed_scroller() -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(100.0),
        border_width: px_sides(2.0, 3.0, 4.0, 5.0),
        border_style: Sides::all(BorderStyle::Solid),
        padding: px_sides(6.0, 7.0, 8.0, 9.0),
        overflow_x: Overflow::Scroll,
        overflow_y: Overflow::Scroll,
        scrollbar_gutter: acacia_ui_style::ScrollbarGutter::Stable,
        ..Default::default()
    }
}

#[test]
fn a_root_reports_its_border_padding_and_scrollbar_gutter() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(computed_to_taffy(&framed_scroller()), 0);
    tree.compute(400.0, 300.0);

    let (border, padding, scrollbar) = tree.final_edges(root);
    assert_eq!(
        border,
        taffy::Rect {
            left: 2.0,
            right: 3.0,
            top: 4.0,
            bottom: 5.0
        }
    );
    assert_eq!(
        padding,
        taffy::Rect {
            left: 6.0,
            right: 7.0,
            top: 8.0,
            bottom: 9.0
        }
    );
    assert_eq!(
        scrollbar,
        taffy::Size {
            width: DEFAULT_SCROLLBAR_WIDTH,
            height: DEFAULT_SCROLLBAR_WIDTH
        }
    );
    assert_eq!(
        tree.content_origin(root),
        (8.0, 12.0),
        "left and top border plus padding"
    );
    assert_eq!(
        tree.trailing_inset(root),
        (10.0, 14.0),
        "right and bottom border plus padding"
    );
    assert_eq!(tree.content_box(root), (182.0, 74.0), "200x100 less both insets");
}

#[test]
fn parent_names_the_box_a_node_hangs_from() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(taffy::Style::default(), 0);
    let child = tree.add_test_node(taffy::Style::default(), 1);
    assert_eq!(tree.parent(child), None, "a node no box holds has no parent");

    tree.add_child(root, child);
    assert_eq!(tree.parent(root), None);
    assert_eq!(tree.parent(child), Some(root));

    tree.remove_child(root, child);
    assert_eq!(tree.parent(child), None);
}

#[test]
fn a_root_resolves_its_explicit_baseline_and_counts_each_change() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        }),
        0,
    );
    assert!(tree.set_explicit_baseline(root, Some(30.0)));
    tree.compute(200.0, 100.0);
    assert_eq!(tree.resolved_baseline(root), Some(30.0));
    assert_eq!(tree.node_data(root).baseline_revision, 1);

    tree.compute(200.0, 100.0);
    assert_eq!(
        tree.node_data(root).baseline_revision,
        1,
        "a baseline that did not move keeps its revision"
    );

    assert!(tree.set_explicit_baseline(root, Some(20.0)));
    tree.compute(200.0, 100.0);
    assert_eq!(tree.resolved_baseline(root), Some(20.0));
    assert_eq!(tree.node_data(root).baseline_revision, 2);
}

#[test]
fn explicit_baseline_none_when_already_none_reports_unchanged() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(taffy::Style::default(), 0);
    assert!(!tree.set_explicit_baseline(root, None));
    assert!(tree.set_explicit_baseline(root, Some(12.0)));
    assert!(tree.set_explicit_baseline(root, None));
    assert!(!tree.set_explicit_baseline(root, None));
}

#[test]
fn layout_styles_compare_by_what_they_lay_out() {
    let narrow = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(10.0),
        ..Default::default()
    };
    let wide = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    assert_eq!(computed_to_taffy(&narrow), computed_to_taffy(&narrow.clone()));
    assert_ne!(computed_to_taffy(&narrow), computed_to_taffy(&wide));
}
