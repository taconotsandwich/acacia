

#[test]
fn a_styled_bar_is_drawn_at_its_own_depth_and_colours_at_rest() {
    let (world, _) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);

    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![],
        "a transparent track paints nothing"
    );
    assert_eq!(
        painted_in(&world, STYLED_THUMB),
        vec![([94.0, 5.0, 2.0, 20.0], 1.0)],
        "the thumb is 2 pixels deep, 4 in from the edge, and half the room \
         the insets leave, rounded to half its depth"
    );
}
