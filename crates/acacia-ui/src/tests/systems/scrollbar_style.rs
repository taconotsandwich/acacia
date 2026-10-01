// -----------------------------------------------------------------------
// Styled scrollbars.
//
// A box's `scrollbar-*` style says how deep its bars are, where the thumb sits
// in them, and their colours at rest and while a pointer is on the bar or is
// dragging its thumb. These cover each state against what was painted.
// -----------------------------------------------------------------------

/// A thin red thumb on no track at rest that thickens on a green track while
/// the bar is hovered: the shape of Slint's Fluent bar, in colours a test can
/// tell apart, with 40 of the 50 pixels the bar runs left for the thumb.
const STYLED_BAR: &str = "scrollbar-size: 14px; scrollbar-thumb-size: 2px; \
    scrollbar-hover-thumb-size: 6px; scrollbar-thumb-inset: 4px; \
    scrollbar-track-inset: 5px; scrollbar-thumb-min-length: 16px; scrollbar-radius: 7px; \
    scrollbar-thumb-color: #ff0000; scrollbar-track-color: transparent; \
    scrollbar-hover-track-color: #00ff00;";

const STYLED_THUMB: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const STYLED_HOVER_TRACK: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The rectangles painted in `fill`, as `[x, y, width, height]`, each with the
/// radius of its corners.
fn painted_in(world: &World, fill: [f32; 4]) -> Vec<([f32; 4], f32)> {
    world
        .resource::<UiDrawList>()
        .rect_instances
        .iter()
        .filter(|rect| rect.color == fill)
        .map(|rect| {
            (
                [
                    rect.position[0],
                    rect.position[1],
                    rect.size[0],
                    rect.size[1],
                ],
                rect.corner_radii[0],
            )
        })
        .collect()
}

/// Report one pointer frame, route it, and paint what it left.
fn pointer_painted(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    pointer_at(world, position, buttons);
    ui_paint_system(world);
}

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

#[test]
fn a_bar_under_the_pointer_is_drawn_hovered() {
    let (mut world, _) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);

    // On the strip, below the thumb.
    pointer_painted(&mut world, [88.0, 40.0], &[]);
    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![([86.0, 0.0, 14.0, 50.0], 7.0)],
        "a hovered bar paints its whole strip in the hover colour"
    );
    assert_eq!(
        painted_in(&world, STYLED_THUMB),
        vec![([90.0, 5.0, 6.0, 20.0], 3.0)],
        "a hovered thumb is drawn at its hover depth, still 4 in from the edge"
    );

    pointer_painted(&mut world, [40.0, 40.0], &[]);
    assert_eq!(painted_in(&world, STYLED_HOVER_TRACK), vec![], "a bar left is at rest");
    assert_eq!(painted_in(&world, STYLED_THUMB), vec![([94.0, 5.0, 2.0, 20.0], 1.0)]);
}

#[test]
fn a_bar_whose_thumb_is_held_stays_hovered_until_it_is_let_go() {
    let (mut world, entity) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);

    // Across the strip from the thumb, which is taken hold of anywhere across
    // the bar however thin it is drawn.
    pointer_painted(&mut world, [88.0, 15.0], &["LeftButton"]);
    assert!(canvas(&world, entity).scrollbar_grab.is_some());

    // Off the bar, a quarter of the thumb's 20 pixels of travel down.
    pointer_painted(&mut world, [40.0, 20.0], &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 12.5]);
    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![([86.0, 0.0, 14.0, 50.0], 7.0)],
        "a bar whose thumb is held is drawn hovered wherever the pointer is"
    );
    assert_eq!(painted_in(&world, STYLED_THUMB), vec![([90.0, 10.0, 6.0, 20.0], 3.0)]);

    pointer_painted(&mut world, [40.0, 20.0], &[]);
    assert_eq!(painted_in(&world, STYLED_HOVER_TRACK), vec![]);
    assert_eq!(painted_in(&world, STYLED_THUMB), vec![([94.0, 10.0, 2.0, 20.0], 1.0)]);
}

#[test]
fn a_bar_with_no_look_of_its_own_is_drawn_the_same_hovered() {
    let (mut world, _) = bar_canvas("", HALF_ON_SCREEN);
    let resting = painted_bars(&world);

    pointer_painted(&mut world, [94.0, 40.0], &[]);
    assert_eq!(painted_bars(&world), resting);
}
