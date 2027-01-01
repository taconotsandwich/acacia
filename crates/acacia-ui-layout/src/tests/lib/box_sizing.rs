// `box-sizing` and `aspect-ratio` through the taffy mapping.
//
// Every expected number is derived from the CSS box model by hand, never from
// a second layout pass: a border box is the content box plus padding plus
// border, and `box-sizing` only decides which of the two the sizing longhands
// name.

/// A 100x50 box with 10px padding and 5px border on every side, holding a
/// child that fills its content box. The child is what makes the content box
/// observable: percentages resolve against it.
fn padded_box(sizing: BoxSizing) -> (Rect, Rect) {
    let mut tree = LayoutTree::new();

    let outer = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(50.0),
        padding: Sides::all(LengthPercentage::Px(10.0)),
        border_width: Sides::all(LengthPercentage::Px(5.0)),
        border_style: Sides::all(BorderStyle::Solid),
        box_sizing: sizing,
        ..Default::default()
    };
    let outer = tree.add_test_node(computed_to_taffy(&outer), 0);

    let inner = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let inner = tree.add_test_node(computed_to_taffy(&inner), 1);

    tree.add_child(outer, inner);
    tree.compute(800.0, 600.0);
    (tree.layout(outer), tree.layout(inner))
}

/// `content-box` is the CSS initial: `width` names the content alone, so the
/// padding and border are added outside it and the box grows.
#[test]
fn content_box_adds_padding_and_border_outside_the_declared_size() {
    let (outer, inner) = padded_box(BoxSizing::ContentBox);

    // 100 content + 2*10 padding + 2*5 border, and 50 + 20 + 10 down.
    assert_eq!((outer.width(), outer.height()), (130.0, 80.0));
    // The content box is exactly the declared size.
    assert_eq!((inner.width(), inner.height()), (100.0, 50.0));
    // Border first, then padding, so the content starts 15px in on both axes.
    assert_eq!((inner.x(), inner.y()), (15.0, 15.0));
}

/// `border-box` names the outer edge instead, so the same padding and border
/// eat into the content rather than growing the box.
#[test]
fn border_box_absorbs_padding_and_border_into_the_declared_size() {
    let (outer, inner) = padded_box(BoxSizing::BorderBox);

    assert_eq!((outer.width(), outer.height()), (100.0, 50.0));
    // 100 - 20 padding - 10 border, and 50 - 20 - 10 down.
    assert_eq!((inner.width(), inner.height()), (70.0, 20.0));
    assert_eq!((inner.x(), inner.y()), (15.0, 15.0));
}

/// The width a box settles on under one constraint, with 10px padding and 5px
/// border on every side.
fn constrained_width(sizing: BoxSizing, style: ComputedStyle) -> f32 {
    let mut tree = LayoutTree::new();
    let node = ComputedStyle {
        display: Display::Flex,
        padding: Sides::all(LengthPercentage::Px(10.0)),
        border_width: Sides::all(LengthPercentage::Px(5.0)),
        border_style: Sides::all(BorderStyle::Solid),
        box_sizing: sizing,
        ..style
    };
    let node = tree.add_test_node(computed_to_taffy(&node), 0);
    tree.compute(800.0, 600.0);
    tree.layout(node).width()
}

/// `box-sizing` governs the min and max bounds as well as the size, so a
/// constraint measures the same box its `width` does.
#[test]
fn the_min_and_max_bounds_measure_the_box_box_sizing_names() {
    let min = ComputedStyle {
        min_width: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    // 100 of content still needs its 30px of padding and border around it.
    assert_eq!(constrained_width(BoxSizing::ContentBox, min.clone()), 130.0);
    assert_eq!(constrained_width(BoxSizing::BorderBox, min), 100.0);

    let max = ComputedStyle {
        width: LengthPercentageAuto::Px(200.0),
        max_width: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    assert_eq!(constrained_width(BoxSizing::ContentBox, max.clone()), 130.0);
    assert_eq!(constrained_width(BoxSizing::BorderBox, max), 100.0);
}

/// The size a lone box settles on.
fn lone_box(style: ComputedStyle) -> Rect {
    let mut tree = LayoutTree::new();
    let node = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            ..style
        }),
        0,
    );
    tree.compute(800.0, 600.0);
    tree.layout(node)
}

/// A ratio derives whichever axis was left `auto`, in either direction.
#[test]
fn an_aspect_ratio_derives_the_axis_that_was_left_auto() {
    let from_width = lone_box(ComputedStyle {
        width: LengthPercentageAuto::Px(160.0),
        aspect_ratio: Some(16.0 / 9.0),
        ..Default::default()
    });
    assert_eq!(from_width.width(), 160.0);
    assert!((from_width.height() - 90.0).abs() < 0.01, "{from_width:?}");

    let from_height = lone_box(ComputedStyle {
        height: LengthPercentageAuto::Px(90.0),
        aspect_ratio: Some(16.0 / 9.0),
        ..Default::default()
    });
    assert!((from_height.width() - 160.0).abs() < 0.01, "{from_height:?}");
    assert_eq!(from_height.height(), 90.0);

    // `auto` is no ratio at all: the empty box keeps its content height.
    let without = lone_box(ComputedStyle {
        width: LengthPercentageAuto::Px(160.0),
        aspect_ratio: None,
        ..Default::default()
    });
    assert_eq!((without.width(), without.height()), (160.0, 0.0));
}

/// The ratio shapes the box `box-sizing` names, so padding and border land
/// outside a content-box ratio and inside a border-box one. A square asks for
/// one number per mode and shows the difference plainly.
#[test]
fn an_aspect_ratio_shapes_the_box_box_sizing_names() {
    let square = ComputedStyle {
        width: LengthPercentageAuto::Px(100.0),
        padding: Sides::all(LengthPercentage::Px(10.0)),
        border_width: Sides::all(LengthPercentage::Px(5.0)),
        border_style: Sides::all(BorderStyle::Solid),
        aspect_ratio: Some(1.0),
        ..Default::default()
    };

    let content = lone_box(ComputedStyle {
        box_sizing: BoxSizing::ContentBox,
        ..square.clone()
    });
    // A square 100x100 content box, with 30px of padding and border around it.
    assert_eq!((content.width(), content.height()), (130.0, 130.0));

    let border = lone_box(ComputedStyle {
        box_sizing: BoxSizing::BorderBox,
        ..square
    });
    assert_eq!((border.width(), border.height()), (100.0, 100.0));
}

/// Only these two longhands reach taffy's sizing mode and ratio, so no other
/// computed value can quietly resize a box.
#[test]
fn the_two_longhands_are_the_only_source_of_a_sizing_mode_or_ratio() {
    let initial = computed_to_taffy(&ComputedStyle::default());
    assert_eq!(initial.box_sizing, taffy::BoxSizing::ContentBox);
    assert_eq!(initial.aspect_ratio, None);

    let busy = computed_to_taffy(&ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(10.0),
        min_height: LengthPercentageAuto::Px(4.0),
        max_width: LengthPercentageAuto::Percent(50.0),
        padding: Sides::all(LengthPercentage::Px(3.0)),
        border_width: Sides::all(LengthPercentage::Px(2.0)),
        row_gap: LengthPercentage::Px(6.0),
        flex_grow: 2.0,
        ..Default::default()
    });
    assert_eq!(busy.box_sizing, taffy::BoxSizing::ContentBox);
    assert_eq!(busy.aspect_ratio, None);

    let set = computed_to_taffy(&ComputedStyle {
        display: Display::Block,
        box_sizing: BoxSizing::BorderBox,
        aspect_ratio: Some(2.5),
        ..Default::default()
    });
    assert_eq!(set.box_sizing, taffy::BoxSizing::BorderBox);
    assert_eq!(set.aspect_ratio, Some(2.5));
}

#[test]
fn border_style_none_or_hidden_contributes_zero_layout_border() {
    let mut tree = LayoutTree::new();
    let box_node = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(50.0),
            border_width: Sides::all(LengthPercentage::Px(10.0)),
            border_style: Sides {
                top: BorderStyle::None,
                right: BorderStyle::Hidden,
                bottom: BorderStyle::Solid,
                left: BorderStyle::Dashed,
            },
            ..Default::default()
        }),
        0,
    );
    tree.compute(400.0, 200.0);
    let rect = tree.layout(box_node);
    // Only left (10px) and bottom (10px) draw; top (none) and right (hidden) are 0.
    assert_eq!((rect.width(), rect.height()), (110.0, 60.0));
}
