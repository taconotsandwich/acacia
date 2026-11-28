// -----------------------------------------------------------------------
// Overflow is two axes. Clipping, hit testing and wheel routing all read the
// used value of the pair, so a box may cut one axis and spill out of the
// other, and a wheel reaches the box that scrolls the way it moves.
// -----------------------------------------------------------------------

#[test]
fn a_visible_axis_beside_a_scrolling_one_is_clipped_too() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 100px;
            overflow-y: scroll; }
#child { position: absolute; left: 0; top: 0; width: 300px; height: 300px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(document, 400, 400);
    let child = node_index(&world, entity, "#child");
    let state = canvas(&world, entity);

    assert_eq!(hit_test_canvas_at(&state, [50.0, 50.0]), Some(child));
    assert_ne!(
        hit_test_canvas_at(&state, [150.0, 50.0]),
        Some(child),
        "a box that scrolls one axis cannot spill out of the other"
    );
}
