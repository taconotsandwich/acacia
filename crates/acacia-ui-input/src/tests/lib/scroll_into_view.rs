

use acacia_ui_api::UiScrollAlignment;
// -----------------------------------------------------------------------
// Scroll into view.
//
// Bringing an element into sight is the boxes above it scrolling, not the
// element moving: each alignment names where in a viewport the element comes
// to rest, and every box out to the root shows the one below it. These cover
// where each alignment lands, what the end of the content does to it, which
// boxes take part, and what that publishes.
// -----------------------------------------------------------------------

#[test]
fn nearest_moves_as_little_as_it_takes_and_nothing_when_it_is_already_shown() {
    let (mut world, entity) = scroll_canvas("", INTO_VIEW_CONTENT);

    // Between the two edges with room on both sides: an element that is
    // already being shown is shown, and neither edge pulls it. This is what
    // makes keeping the focus visible cheap enough to ask for on every move.
    let (moved, published) = show_element(
        &mut world,
        entity,
        "near",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(!moved, "nothing has to move to show what is already shown");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
    assert_eq!(published, Vec::new());

    // Below what is shown: up to the bottom edge, not the top one.
    let (moved, _) = show_element(
        &mut world,
        entity,
        "far",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 90.0]);

    // Above what is shown: down to the top edge, the other way round.
    wheel_at(&mut world, [20.0, 20.0], [0.0, -30.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 120.0]);
    let (moved, _) = show_element(
        &mut world,
        entity,
        "near",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);
}
