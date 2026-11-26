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
pub(super) fn box_doc(declarations: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#box {{ position: absolute; left: 20px; top: 10px; width: 100px; height: 50px;
       {declarations} }}
</style></head><body><div id="box"></div></body></html>"#
    )
}

/// One node's canvas-space rect, as `[x, y, width, height]`.
pub(super) fn canvas_rect(world: &World, entity: acacia_core::Entity, node: u32) -> [f32; 4] {
    let rect = canvas(world, entity)
        .layout_rect(node)
        .expect("a laid-out node");
    [rect.x, rect.y, rect.width, rect.height]
}

/// Two rects are the same place, to within the error a few float multiplies
/// leave behind.
pub(super) fn assert_rect(actual: [f32; 4], expected: [f32; 4]) {
    assert!(
        actual
            .iter()
            .zip(expected.iter())
            .all(|(a, b)| (a - b).abs() < 1.0e-3),
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn an_untransformed_box_reports_the_rect_it_was_laid_out_at() {
    let (world, entity) = input_canvas(&box_doc(""), 400, 300);
    let node = node_index(&world, entity, "#box");

    assert_rect(canvas_rect(&world, entity, node), [20.0, 10.0, 100.0, 50.0]);
}

#[test]
fn a_transformed_box_reports_the_rect_it_is_drawn_at() {
    let (world, entity) = input_canvas(&box_doc("transform: translate(30px, 5px);"), 400, 300);
    let node = node_index(&world, entity, "#box");
    assert_rect(canvas_rect(&world, entity, node), [50.0, 15.0, 100.0, 50.0]);

    // The initial origin is the box's own centre, so a box that doubles grows
    // in every direction rather than only right and down.
    let (world, entity) = input_canvas(&box_doc("transform: scale(2);"), 400, 300);
    let node = node_index(&world, entity, "#box");
    assert_rect(
        canvas_rect(&world, entity, node),
        [-30.0, -15.0, 200.0, 100.0],
    );
}

#[test]
fn the_origin_says_which_point_the_box_is_transformed_about() {
    let (world, entity) = input_canvas(
        &box_doc("transform-origin: left top; transform: scale(2);"),
        400,
        300,
    );
    let node = node_index(&world, entity, "#box");

    // Pinned at its own top-left corner, the box grows right and down only.
    assert_rect(
        canvas_rect(&world, entity, node),
        [20.0, 10.0, 200.0, 100.0],
    );
}
