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

#[test]
fn a_wheel_scrolls_the_nearest_box_whose_axis_it_moves() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 0; top: 0; width: 100px; height: 100px;
         overflow-y: scroll; }
#inner { position: absolute; left: 0; top: 0; width: 80px; height: 160px;
         overflow-x: scroll; overflow-y: hidden; }
#wide { position: absolute; left: 0; top: 0; width: 300px; height: 50px; }
</style></head><body><div id="outer"><div id="inner"><div id="wide"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");

    scroll_at(&mut world, [20.0, 20.0], [-20.0, 0.0]);
    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.nodes[inner as usize].scroll_offset,
            [20.0, 0.0],
            "the horizontal wheel reaches the box that scrolls horizontally"
        );
        assert_eq!(state.nodes[outer as usize].scroll_offset, [0.0, 0.0]);
    }

    scroll_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    let state = canvas(&world, entity);
    assert_eq!(
        state.nodes[outer as usize].scroll_offset,
        [0.0, 20.0],
        "the vertical wheel passes the box whose vertical axis is hidden"
    );
    assert_eq!(state.nodes[inner as usize].scroll_offset, [20.0, 0.0]);
}

/// Point at `position` and turn the wheel by `delta`.
fn scroll_at(world: &mut World, position: [f32; 2], delta: [f32; 2]) {
    drive_window_wheel(world, position, &[], delta);
    ui_input_system(world);
}
