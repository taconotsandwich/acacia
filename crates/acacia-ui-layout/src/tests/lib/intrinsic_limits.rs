#[test]
fn wrapping_flex_honors_intrinsic_min_width_over_smaller_fixed_width() {
    let make = |parent_width: f32, min_width: LengthPercentageAuto| {
        let mut tree = LayoutTree::new();
        let root = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(parent_width),
                ..Default::default()
            }),
            0,
        );
        let flex = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Flex,
                flex_wrap: FlexWrap::Wrap,
                width: LengthPercentageAuto::Px(10.0),
                min_width,
                ..Default::default()
            }),
            1,
        );
        for dom in 2..=3 {
            let child = tree.add_test_node(
                computed_to_taffy(&ComputedStyle {
                    display: Display::Block,
                    width: LengthPercentageAuto::Px(20.0),
                    height: LengthPercentageAuto::Px(20.0),
                    ..Default::default()
                }),
                dom,
            );
            tree.add_child(flex, child);
        }
        tree.add_child(root, flex);
        tree.compute(800.0, 600.0);
        tree.layout(flex).width()
    };

    assert_eq!(make(800.0, LengthPercentageAuto::MinContent), 20.0);
    assert_eq!(make(800.0, LengthPercentageAuto::MaxContent), 40.0);
    assert_eq!(make(800.0, LengthPercentageAuto::FitContent), 40.0);
    assert_eq!(make(30.0, LengthPercentageAuto::FitContent), 30.0);
    assert_eq!(make(10.0, LengthPercentageAuto::FitContent), 20.0);
}

#[test]
fn intrinsic_min_width_respects_content_box_and_border_box_padding() {
    let measure = |box_sizing: BoxSizing| {
        let mut tree = LayoutTree::new();
        let root = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(200.0),
                ..Default::default()
            }),
            0,
        );
        let flex = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Flex,
                flex_wrap: FlexWrap::Wrap,
                box_sizing,
                width: LengthPercentageAuto::Px(10.0),
                min_width: LengthPercentageAuto::MinContent,
                padding: Sides::all(LengthPercentage::Px(5.0)),
                ..Default::default()
            }),
            1,
        );
        let child = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(20.0),
                height: LengthPercentageAuto::Px(20.0),
                ..Default::default()
            }),
            2,
        );
        tree.add_child(flex, child);
        tree.add_child(root, flex);
        tree.compute(800.0, 600.0);
        tree.layout(flex).width()
    };

    assert_eq!(measure(BoxSizing::ContentBox), 30.0);
    assert_eq!(measure(BoxSizing::BorderBox), 30.0);
}
