// -----------------------------------------------------------------------
// Scroll anchoring.
//
// A box that has scrolled keeps showing what it was showing when the layout
// under it changes: the offset is whatever puts the content the viewer was
// reading back where it was. These cover which content is held still, which
// is not, and which boxes take part at all.
// -----------------------------------------------------------------------

/// A 100x50 box scrolling a column of 20px rows under one box whose height a
/// test changes to move everything below it.
const ANCHOR_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#viewport { width: 100px; height: 50px; overflow: scroll; }
#grower { width: 100px; height: 20px; }
.row { width: 100px; height: 20px; }
</style></head><body><div id="viewport"><div id="grower"></div><div class="row" id="r0"></div><div class="row" id="r1"></div><div class="row" id="r2"></div><div class="row" id="r3"></div></div></body></html>"#;

/// Write one longhand on an authored id and lay the document out again, which
/// is the relayout an anchor has to survive.
fn restyle(
    world: &mut World,
    entity: acacia_core::Entity,
    authored_id: &str,
    property: &str,
    value: &crate::UiPropertyValue,
) {
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let node = state
            .find_authored_node(authored_id)
            .expect("the test document authors this id");
        set_inline_style_property(state, node, property, value);
    }
    ui_style_resolution_system(world);
    ui_layout_system(world);
}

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
fn a_box_resting_at_its_start_holds_nothing_still() {
    let (mut world, entity) = input_canvas(ANCHOR_DOC, 200, 200);

    // The box above the rows is emptied first, so the first row is what the
    // viewport shows at its top edge. Growing the box back pushes that row
    // down, and a box that held it still would scroll away from its own start
    // -- which is exactly what stops a list from growing into its own top.
    restyle(&mut world, entity, "grower", "height", &px_value(0.0));
    restyle(&mut world, entity, "grower", "height", &px_value(60.0));
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a box showing its own start keeps showing it"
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
