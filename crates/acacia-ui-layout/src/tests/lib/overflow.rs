// -----------------------------------------------------------------------
// Each overflow axis reaches taffy on its own, and reaches it as the used
// value the style crate paired the two axes into.
// -----------------------------------------------------------------------

fn taffy_overflow(x: Overflow, y: Overflow) -> taffy::Point<taffy::Overflow> {
    computed_to_taffy(&ComputedStyle {
        display: Display::Block,
        overflow_x: x,
        overflow_y: y,
        ..Default::default()
    })
    .overflow
}

#[test]
fn each_axis_reaches_taffy_on_its_own() {
    assert_eq!(
        taffy_overflow(Overflow::Clip, Overflow::Visible),
        taffy::Point {
            x: taffy::Overflow::Clip,
            y: taffy::Overflow::Visible
        }
    );
}

#[test]
fn a_scrolling_axis_makes_a_scroll_container_of_the_box() {
    // `auto` and `scroll` both scroll; the gutter taffy reserves for either is
    // `scrollbar_width`, which no box asks for yet.
    let auto = taffy_overflow(Overflow::Auto, Overflow::Auto);
    assert_eq!(auto.x, taffy::Overflow::Scroll);
    assert!(auto.y.is_scroll_container());
}

#[test]
fn taffy_sees_the_used_value_of_a_paired_axis() {
    assert_eq!(
        taffy_overflow(Overflow::Visible, Overflow::Scroll),
        taffy::Point {
            x: taffy::Overflow::Scroll,
            y: taffy::Overflow::Scroll
        },
        "a `visible` axis beside a scrolling one is used as `auto`"
    );
}

#[test]
fn a_scroll_container_takes_its_automatic_minimum_size_from_nothing() {
    // A flex item that scrolls may shrink below its content, which is what
    // makes a scrolling box hold a longer child at all.
    let mut tree = LayoutTree::new();
    let row = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    let scroller = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            overflow_y: Overflow::Scroll,
            flex_shrink: 1.0,
            ..Default::default()
        }),
        1,
    );
    let tall = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(400.0),
            ..Default::default()
        }),
        2,
    );
    tree.set_root(row);
    tree.add_child(row, scroller);
    tree.add_child(scroller, tall);
    tree.compute(100.0, 100.0);

    assert!(
        tree.layout(scroller).width() <= 100.0,
        "a scrolling box shrinks to its container instead of to its content"
    );
}

#[test]
fn scrollbar_gutter_and_width_reserve_space_only_when_requested() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(200.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );

    let make_scroller = |gutter, width, sizing| ComputedStyle {
        display: Display::Block,
        box_sizing: sizing,
        overflow_y: Overflow::Auto,
        scrollbar_gutter: gutter,
        scrollbar_width: width,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(40.0),
        ..Default::default()
    };

    let auto_g = tree.add_test_node(
        computed_to_taffy(&make_scroller(
            acacia_ui_style::ScrollbarGutter::Auto,
            acacia_ui_style::ScrollbarWidth::Auto,
            acacia_ui_style::BoxSizing::BorderBox,
        )),
        1,
    );
    let stable_g = tree.add_test_node(
        computed_to_taffy(&make_scroller(
            acacia_ui_style::ScrollbarGutter::Stable,
            acacia_ui_style::ScrollbarWidth::Auto,
            acacia_ui_style::BoxSizing::BorderBox,
        )),
        2,
    );
    let thin_g = tree.add_test_node(
        computed_to_taffy(&make_scroller(
            acacia_ui_style::ScrollbarGutter::Stable,
            acacia_ui_style::ScrollbarWidth::Thin,
            acacia_ui_style::BoxSizing::BorderBox,
        )),
        3,
    );
    let none_g = tree.add_test_node(
        computed_to_taffy(&make_scroller(
            acacia_ui_style::ScrollbarGutter::Stable,
            acacia_ui_style::ScrollbarWidth::None,
            acacia_ui_style::BoxSizing::BorderBox,
        )),
        4,
    );
    let both_g = tree.add_test_node(
        computed_to_taffy(&make_scroller(
            acacia_ui_style::ScrollbarGutter::StableBothEdges,
            acacia_ui_style::ScrollbarWidth::Thin,
            acacia_ui_style::BoxSizing::ContentBox,
        )),
        5,
    );

    let child_style = computed_to_taffy(&ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    });
    let c_auto = tree.add_test_node(child_style.clone(), 10);
    let c_stable = tree.add_test_node(child_style.clone(), 11);
    let c_thin = tree.add_test_node(child_style.clone(), 12);
    let c_none = tree.add_test_node(child_style.clone(), 13);
    let c_both = tree.add_test_node(child_style, 14);

    for (p, c) in [
        (auto_g, c_auto),
        (stable_g, c_stable),
        (thin_g, c_thin),
        (none_g, c_none),
        (both_g, c_both),
    ] {
        tree.add_child(root, p);
        tree.add_child(p, c);
    }
    tree.compute(200.0, 200.0);

    assert_eq!(tree.layout(c_auto).width(), 100.0);
    assert_eq!(tree.layout(c_stable).width(), 100.0 - DEFAULT_SCROLLBAR_WIDTH);
    assert_eq!(tree.layout(c_thin).width(), 100.0 - THIN_SCROLLBAR_WIDTH);
    assert_eq!(tree.layout(c_none).width(), 100.0);
    assert_eq!(tree.layout(both_g).width(), 100.0);
    assert_eq!(tree.layout(c_both).x(), THIN_SCROLLBAR_WIDTH);
    assert_eq!(tree.layout(c_both).width(), 100.0 - 2.0 * THIN_SCROLLBAR_WIDTH);
}

/// `stable both-edges` mirrors the gutter onto the inline-start padding: the
/// left one in `ltr`, the right one in `rtl`.
#[test]
fn a_both_edges_gutter_mirrors_onto_the_inline_start_padding() {
    let padding = |direction| {
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            direction,
            overflow_y: Overflow::Scroll,
            scrollbar_gutter: acacia_ui_style::ScrollbarGutter::StableBothEdges,
            padding: Sides::all(LengthPercentage::Px(5.0)),
            ..Default::default()
        })
        .padding
    };
    let widened = taffy::LengthPercentage::length(5.0 + DEFAULT_SCROLLBAR_WIDTH);
    let authored = taffy::LengthPercentage::length(5.0);

    let ltr = padding(acacia_text::Direction::Ltr);
    assert_eq!((ltr.left, ltr.right), (widened, authored));
    let rtl = padding(acacia_text::Direction::Rtl);
    assert_eq!((rtl.left, rtl.right), (authored, widened));
}

/// A `calc()` inline-start padding resolves at layout, and the mirrored
/// gutter is added to what it resolves to.
#[test]
fn a_both_edges_gutter_adds_to_a_calc_inline_start_padding() {
    let content_box = |direction, css: &str| {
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
        let mut scroller_style = ComputedStyle {
            display: Display::Block,
            box_sizing: BoxSizing::BorderBox,
            direction,
            width: LengthPercentageAuto::Px(200.0),
            height: LengthPercentageAuto::Px(100.0),
            overflow_y: Overflow::Scroll,
            scrollbar_gutter: acacia_ui_style::ScrollbarGutter::StableBothEdges,
            ..Default::default()
        };
        apply_inline_css(&mut scroller_style, css);
        let scroller = tree.add_test_node(computed_to_taffy(&scroller_style), 1);
        let content = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                height: LengthPercentageAuto::Px(10.0),
                ..Default::default()
            }),
            2,
        );
        tree.add_child(root, scroller);
        tree.add_child(scroller, content);
        tree.compute(400.0, 300.0);
        tree.layout(content)
    };

    // 10% of the 400px containing block plus 4px is 44px; the gutter adds 12px.
    let ltr = content_box(acacia_text::Direction::Ltr, "padding-left: calc(10% + 4px);");
    assert_eq!(ltr.x(), 56.0);
    assert_eq!(ltr.width(), 200.0 - 56.0 - DEFAULT_SCROLLBAR_WIDTH);
    let rtl = content_box(acacia_text::Direction::Rtl, "padding-right: calc(10% + 4px);");
    assert_eq!(rtl.width(), 200.0 - 56.0 - DEFAULT_SCROLLBAR_WIDTH);
}

/// A `calc()` row gap resolves against the height inside the box, and the
/// gutter of a horizontal scrollbar takes its share of that height.
#[test]
fn a_calc_row_gap_resolves_inside_the_horizontal_scrollbar_gutter() {
    let mut grid_style = ComputedStyle {
        display: Display::Grid,
        align_content: AlignContent::Start,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(200.0),
        overflow_x: Overflow::Scroll,
        scrollbar_gutter: acacia_ui_style::ScrollbarGutter::Stable,
        ..Default::default()
    };
    apply_inline_css(&mut grid_style, "row-gap: calc(50% - 4px);");
    let mut tree = LayoutTree::new();
    let grid = tree.add_test_node(computed_to_taffy(&grid_style), 0);
    let row_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    let first = tree.add_test_node(computed_to_taffy(&row_style), 1);
    let second = tree.add_test_node(computed_to_taffy(&row_style), 2);
    tree.set_children(grid, &[first, second]);
    tree.compute(400.0, 400.0);

    // 200px less the 12px gutter leaves 188px: half of it less 4px is 90px.
    assert_eq!(tree.layout(second).y(), 20.0 + 90.0);
}
