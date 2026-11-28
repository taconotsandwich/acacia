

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
