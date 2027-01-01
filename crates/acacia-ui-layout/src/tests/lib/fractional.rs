/// Three equal flex items share a 100px row as thirds: layout keeps the
/// fractions, and each item starts exactly where the one before it ends.
#[test]
fn flex_thirds_of_a_hundred_pixels_keep_their_fractions() {
    let mut tree = LayoutTree::new();
    let row = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            width: LengthPercentageAuto::Px(100.0),
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        0,
    );
    let third = ComputedStyle {
        display: Display::Block,
        flex_grow: 1.0,
        flex_basis: LengthPercentageAuto::Px(0.0),
        ..Default::default()
    };
    let items: Vec<_> = (1..=3)
        .map(|index| {
            let item = tree.add_test_node(computed_to_taffy(&third), index);
            tree.add_child(row, item);
            item
        })
        .collect();
    tree.compute(100.0, 20.0);

    let boxes: Vec<Rect> = items.iter().map(|&item| tree.layout(item)).collect();
    // Flex grow hands each item a third of the free space, as f32 holds a
    // third, and the items follow one another by f32 sums.
    let share = 100.0 * (1.0_f32 / 3.0);
    let widths: Vec<f32> = boxes.iter().map(|rect| rect.width()).collect();
    assert_eq!(widths, [share; 3], "each item is a third of the row");
    let lefts: Vec<f32> = boxes.iter().map(|rect| rect.x()).collect();
    assert_eq!(lefts, [0.0, share, share + share], "the items start at the thirds");
    for pair in boxes.windows(2) {
        assert_eq!(
            pair[0].x() + pair[0].width(),
            pair[1].x(),
            "an item starts exactly where the one before it ends: {boxes:?}"
        );
    }
    assert_eq!(
        boxes[2].x() + boxes[2].width(),
        share + share + share,
        "the last item ends at the row's end"
    );
}

/// Two boxes that meet at one edge keep meeting at the same fractional
/// value wherever their parent starts: nothing is rounded in layout.
#[test]
fn adjacent_boxes_under_a_fractional_origin_keep_their_fractional_edges() {
    let mut tree = LayoutTree::new();

    let root_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    let root = tree.add_test_node(computed_to_taffy(&root_style), 0);

    let mut frame_style = ComputedStyle {
        position: Position::Absolute,
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    frame_style.inset.left = LengthPercentageAuto::Px(10.4);
    frame_style.inset.top = LengthPercentageAuto::Px(5.3);
    let frame = tree.add_test_node(computed_to_taffy(&frame_style), 1);

    let first_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(20.3),
        ..Default::default()
    };
    let first = tree.add_test_node(computed_to_taffy(&first_style), 2);

    let second_style = ComputedStyle {
        display: Display::Block,
        flex_grow: 1.0,
        ..Default::default()
    };
    let second = tree.add_test_node(computed_to_taffy(&second_style), 3);

    tree.add_child(root, frame);
    tree.add_child(frame, first);
    tree.add_child(frame, second);
    tree.compute(200.0, 100.0);

    let frame_box = tree.layout(frame);
    let span = |node| {
        let own = tree.layout(node);
        [frame_box.x() + own.x(), frame_box.x() + own.x() + own.width()]
    };
    let ([first_left, first_right], [second_left, second_right]) = (span(first), span(second));
    assert_eq!(first_right, second_left, "the boxes share their edge");
    // The second grows into what the first leaves of the frame's 100px.
    let first_right_expected = 10.4_f32 + 20.3;
    assert_eq!(
        [first_left, first_right, second_left, second_right],
        [
            10.4,
            first_right_expected,
            first_right_expected,
            first_right_expected + (100.0 - 20.3)
        ],
        "frame at 10.4: first spans 10.4..30.7, second 30.7..110.4",
    );
    assert_eq!([frame_box.y(), frame_box.height()], [5.3, 20.0], "frame top and height");
}
