// -----------------------------------------------------------------------
// Scroll anchoring.
//
// A box that has scrolled keeps showing what it was showing when the layout
// under it changes: the offset is whatever puts the content the viewer was
// reading back where it was. These cover which content is held still, which
// is not, and which boxes take part at all.
// -----------------------------------------------------------------------

#[test]
fn content_that_grows_above_the_band_leaves_the_band_where_it_was() {
    let (mut world, entity) = input_canvas(ANCHOR_DOC, 200, 200);

    // Two lines down: the band shows `r1` at its top edge.
    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);

    // Everything below the grower moves down by forty. An offset that did not
    // move with it would show the grower where the rows were.
    restyle(&mut world, entity, "grower", "height", &px_value(60.0));
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 80.0],
        "the row that was at the top edge is still at the top edge"
    );
}

#[test]
fn content_that_grows_inside_the_band_leaves_the_band_where_it_was() {
    let (mut world, entity) = input_canvas(ANCHOR_DOC, 200, 200);

    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);

    // A row further down the band grows. What the viewer is reading at the top
    // edge has not moved, so neither does the offset: only content above the
    // band pushes it.
    restyle(&mut world, entity, "r2", "height", &px_value(60.0));
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 40.0],
        "the box holds the top of what it shows, not the bottom of it"
    );
}

#[test]
fn content_that_shrinks_above_the_band_pulls_the_band_back_up() {
    let (mut world, entity) = input_canvas(ANCHOR_DOC, 200, 200);

    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);

    // Twenty pixels leave the top of the content, so the row at the top edge
    // is twenty pixels earlier and the offset follows it back.
    restyle(&mut world, entity, "grower", "height", &px_value(0.0));
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 20.0],
        "an anchor holds content still in both directions"
    );
}

#[test]
fn anchoring_reports_nothing_because_nothing_moved_on_screen() {
    let (mut world, entity) = input_canvas(ANCHOR_DOC, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);

    restyle(&mut world, entity, "grower", "height", &px_value(60.0));
    assert_eq!(
        frame_scrolls(&world),
        vec![(viewport, [0.0, 40.0])],
        "the wheel is the only scroll this frame: an offset that keeps the \
         content still moved nothing anyone can see"
    );
}
