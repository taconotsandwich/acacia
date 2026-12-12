/// Two boxes that meet at one edge must meet at one pixel, wherever their
/// parent starts inside a pixel: each edge rounds where it is in the root's
/// space, not its offset from a parent that was rounded on its own.
#[test]
fn adjacent_boxes_under_a_fractional_origin_share_their_edge_pixel() {
    let mut tree = LayoutTree::new();

    let root_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    let root = tree.add_node(computed_to_taffy(&root_style), 0);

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
    let frame = tree.add_node(computed_to_taffy(&frame_style), 1);

    let first_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(20.3),
        ..Default::default()
    };
    let first = tree.add_node(computed_to_taffy(&first_style), 2);

    let second_style = ComputedStyle {
        display: Display::Block,
        flex_grow: 1.0,
        ..Default::default()
    };
    let second = tree.add_node(computed_to_taffy(&second_style), 3);

    tree.add_child(root, frame);
    tree.add_child(frame, first);
    tree.add_child(frame, second);
    tree.compute(200.0, 100.0);

    let frame_box = tree.layout(frame);
    let span = |node| {
        let own = tree.layout(node);
        [frame_box.x + own.x, frame_box.x + own.x + own.width]
    };
    let ([first_left, first_right], [second_left, second_right]) = (span(first), span(second));
    assert_eq!(
        [first_left, first_right, second_left, second_right],
        [10.0, 31.0, 31.0, 110.0],
        "frame at 10.4: first spans 10.4..30.7, second 30.7..110.4",
    );
    assert_eq!([frame_box.y, frame_box.height], [5.0, 20.0]);
}
