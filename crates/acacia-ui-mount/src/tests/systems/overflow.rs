// -----------------------------------------------------------------------
// Overflow is two axes. Clipping, hit testing and wheel routing all read the
// used value of the pair, so a box may cut one axis and spill out of the
// other, and a wheel reaches the box that scrolls the way it moves.
// -----------------------------------------------------------------------

#[test]
fn a_visible_axis_beside_a_scrolling_one_is_clipped_too() {
    let document = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 100px;
            overflow-y: scroll; }
#child { position: absolute; left: 0; top: 0; width: 300px; height: 300px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(document, 400, 400);
    let child = node_index(&world, entity, "#child");
    let state = canvas(&world, entity);

    assert_eq!(hit_test_canvas_at(&world, &state, [50.0, 50.0]), Some(child));
    assert_ne!(
        hit_test_canvas_at(&world, &state, [150.0, 50.0]),
        Some(child),
        "a box that scrolls one axis cannot spill out of the other"
    );
}

#[test]
fn a_positioned_box_escapes_the_clip_of_a_box_between_it_and_its_containing_block() {
    let document = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scope { position: relative; width: 200px; height: 200px; }
#clipper { width: 50px; height: 50px; overflow: hidden; }
#escapee { position: absolute; left: 0; top: 0; width: 150px; height: 150px; }
</style></head><body><div id="scope"><div id="clipper"><div id="escapee"></div></div></div></body></html>"#;
    let (world, entity) = input_canvas(document, 400, 400);
    let escapee = node_index(&world, entity, "#escapee");
    let state = canvas(&world, entity);

    assert_eq!(hit_test_canvas_at(&world, &state, [20.0, 20.0]), Some(escapee));
    assert_eq!(
        hit_test_canvas_at(&world, &state, [100.0, 100.0]),
        Some(escapee),
        "the box it is laid out against is outside the clip, so the clip does not cut it"
    );
}
