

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

#[test]
pub(super) fn a_transformed_box_is_pointed_at_where_it_is_drawn() {
    crate::test_support::systems::a_transformed_box_is_pointed_at_where_it_is_drawn();
}

#[test]
fn a_turned_box_is_pointed_at_inside_its_turned_edges_and_not_its_bounds() {
    // A quarter turn about the box's centre swaps its width and height, so it
    // reaches further down the canvas than it was laid out and no longer
    // reaches as far across it.
    let (world, entity) = input_canvas(&box_doc("rotate: 90deg;"), 400, 300);
    let node = node_index(&world, entity, "#box");

    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_at(&world, &state, [70.0, 80.0]),
        Some(node),
        "a point the turned box covers is a hit, though the laid-out box did not reach it"
    );
    assert_ne!(
        hit_test_canvas_at(&world, &state, [110.0, 35.0]),
        Some(node),
        "a point only the laid-out box covered is not a hit: the pointer goes \
         through the transform rather than being tested against its bounds"
    );
}

#[test]
fn a_transform_carries_the_whole_subtree_with_it() {
    let document = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 0; top: 0; width: 100px; height: 100px;
         transform: translate(50px, 50px); }
#inner { position: absolute; left: 10px; top: 10px; width: 20px; height: 20px; }
</style></head><body><div id="outer"><div id="inner"></div></div></body></html>"#;
    let (world, entity) = input_canvas(document, 400, 300);
    let inner = node_index(&world, entity, "#inner");

    assert_rect(canvas_rect(&world, entity, inner), [60.0, 60.0, 20.0, 20.0]);
    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_at(&world, &state, [65.0, 65.0]),
        Some(inner),
        "a child of a transformed box moves with it"
    );
}

#[test]
fn an_untransformed_clipping_box_confines_its_descendants_where_it_was_laid_out() {
    let (world, entity) = input_canvas(&clip_doc(""), 400, 300);
    let child = node_index(&world, entity, "#child");

    let state = canvas(&world, entity);
    assert_eq!(hit_test_canvas_at(&world, &state, [25.0, 25.0]), Some(child));
    assert_ne!(hit_test_canvas_at(&world, &state, [125.0, 25.0]), Some(child));
}

#[test]
fn a_subtree_flattened_onto_a_line_cannot_be_pointed_at() {
    let (world, entity) = input_canvas(&clip_doc("scale: 0 1;"), 400, 300);
    let clip = node_index(&world, entity, "#clip");
    let child = node_index(&world, entity, "#child");

    let state = canvas(&world, entity);
    for x in [0.0, 25.0, 125.0] {
        assert_ne!(
            hit_test_canvas_at(&world, &state, [x, 25.0]),
            Some(child),
            "a subtree with no area covers nothing"
        );
        assert_ne!(hit_test_canvas_at(&world, &state, [x, 25.0]), Some(clip));
    }
}
