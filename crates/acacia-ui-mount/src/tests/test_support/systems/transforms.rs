// A transform never moves a box in the layout tree: the box is laid out where
// its ancestors put it, and the whole subtree is mapped afterwards. These
// tests pin what an author writes reaching everything that answers in canvas
// space -- the rect a binding asks for, the pointer, the scissor and the draw
// list -- and reaching it as a matrix rather than as a moved rectangle, so a
// turned box is pointed at and drawn where it is, rather than anywhere inside
// its bounds.

/// A single absolutely positioned box, away from the canvas origin so a
/// transform about its own centre is visibly not a transform about the
/// canvas's. `declarations` is written into the box's own rule.
pub fn box_doc(declarations: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#box {{ position: absolute; left: 20px; top: 10px; width: 100px; height: 50px;
       {declarations} }}
</style></head><body><div id="box"></div></body></html>"#
    )
}

/// A clipping box holding a child far larger than itself, with `declarations`
/// written into the clipping box's own rule.
pub fn clip_doc(declarations: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#clip {{ position: absolute; left: 0; top: 0; width: 50px; height: 50px; overflow: hidden;
        {declarations} }}
#child {{ position: absolute; left: 0; top: 0; width: 200px; height: 200px;
         background-color: rgb(255, 0, 0); }}
</style></head><body><div id="clip"><div id="child"></div></div></body></html>"#
    )
}

/// One node's canvas-space rect, as `[x, y, width, height]`.
pub fn canvas_rect(world: &World, entity: acacia_core::Entity, node: acacia_core::Entity) -> [f32; 4] {
    let rect = canvas(world, entity)
        .layout_rect(world, node)
        .expect("a laid-out node");
    [rect.x(), rect.y(), rect.width(), rect.height()]
}

/// Two rects are the same place, to within the error a few float multiplies
/// leave behind.
pub fn assert_rect(actual: [f32; 4], expected: [f32; 4]) {
    assert!(
        actual
            .iter()
            .zip(expected.iter())
            .all(|(a, b)| (a - b).abs() < 1.0e-3),
        "expected {expected:?}, got {actual:?}"
    );
}

pub fn a_transformed_box_is_pointed_at_where_it_is_drawn() {
    let (world, entity) = input_canvas(&box_doc("translate: 200px 100px;"), 400, 300);
    let node = node_index(&world, entity, "#box");

    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_at(&world, &state, [250.0, 130.0]),
        Some(node),
        "the box is where the transform put it"
    );
    assert_ne!(
        hit_test_canvas_at(&world, &state, [50.0, 30.0]),
        Some(node),
        "and is no longer where it was laid out"
    );
}
