// -----------------------------------------------------------------------
// Overflow is two axes. Clipping, hit testing and wheel routing all read the
// used value of the pair, so a box may cut one axis and spill out of the
// other, and a wheel reaches the box that scrolls the way it moves.
// -----------------------------------------------------------------------

#[test]
fn clipping_one_axis_leaves_the_other_unbounded() {
    let document = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#clip { position: absolute; left: 0; top: 0; width: 50px; height: 50px;
        overflow-x: clip; overflow-y: visible; }
#child { position: absolute; left: 0; top: 0; width: 200px; height: 200px;
         background-color: red; }
</style></head><body><div id="clip"><div id="child"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    let child = node_index(&world, entity, "#child");

    {
        let state = canvas(&world, entity);
        assert_eq!(
            hit_test_canvas_at(&world, &state, [25.0, 120.0]),
            Some(child),
            "the axis left visible spills, so the child is hit below the box"
        );
        assert_ne!(
            hit_test_canvas_at(&world, &state, [120.0, 25.0]),
            Some(child),
            "the clipped axis cuts the child at the box's edge"
        );
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    let scissor = draw_list
        .batches
        .iter()
        .filter_map(|batch| draw_list.scissor(batch))
        .find(|scissor| scissor[2] == 50)
        .expect("the clipped axis scissors what the child paints");
    assert_eq!(scissor[0], 0, "the clipped axis keeps the box's edges");
    assert!(
        scissor[3] > 100_000,
        "the axis left visible scissors nothing, got {}",
        scissor[3]
    );
}
