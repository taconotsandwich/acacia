// -----------------------------------------------------------------------
// Styled scrollbars.
//
// A box's `::-acacia-scrollbar*` rules say how deep its bars are, where the
// thumb sits in them, and their colours at rest and while hovered or held.
// These cover each state against what was painted.
// -----------------------------------------------------------------------

/// Report one pointer frame, resolve styles, and paint what it left.
fn pointer_painted(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    pointer_frame(world, position, buttons);
    ui_paint_system(world);
}

#[test]
fn a_bar_under_the_pointer_is_drawn_hovered() {
    let (mut world, _) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);

    // On the track below the thumb: strip hovers, thumb stays at rest depth.
    pointer_painted(&mut world, [88.0, 40.0], &[]);
    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![([86.0, 0.0, 14.0, 50.0], 7.0)],
        "a hovered bar paints its whole strip in the hover colour"
    );
    assert_eq!(
        painted_in(&world, STYLED_THUMB),
        vec![([94.0, 5.0, 2.0, 20.0], 1.0)],
        "hovering the track leaves the thumb at its resting depth"
    );

    // On the thumb itself: strip stays hovered and thumb takes its hover depth.
    pointer_painted(&mut world, [88.0, 15.0], &[]);
    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![([86.0, 0.0, 14.0, 50.0], 7.0)],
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
