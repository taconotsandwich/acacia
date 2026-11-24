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
fn box_doc(declarations: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#box {{ position: absolute; left: 20px; top: 10px; width: 100px; height: 50px;
       {declarations} }}
</style></head><body><div id="box"></div></body></html>"#
    )
}

/// A clipping box holding a child far larger than itself, with `declarations`
/// written into the clipping box's own rule.
fn clip_doc(declarations: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#clip {{ position: absolute; left: 0; top: 0; width: 50px; height: 50px; overflow: hidden;
        {declarations} }}
#child {{ position: absolute; left: 0; top: 0; width: 200px; height: 200px;
         background-color: rgb(255, 0, 0); }}
</style></head><body><div id="clip"><div id="child"></div></div></body></html>"#
    )
}

/// One node's canvas-space rect, as `[x, y, width, height]`.
fn canvas_rect(world: &World, entity: acacia_core::Entity, node: u32) -> [f32; 4] {
    let rect = canvas(world, entity)
        .layout_rect(node)
        .expect("a laid-out node");
    [rect.x, rect.y, rect.width, rect.height]
}

/// Two rects are the same place, to within the error a few float multiplies
/// leave behind.
fn assert_rect(actual: [f32; 4], expected: [f32; 4]) {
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

#[test]
fn a_transformed_box_is_pointed_at_where_it_is_drawn() {
    let (world, entity) = input_canvas(&box_doc("translate: 200px 100px;"), 400, 300);
    let node = node_index(&world, entity, "#box");

    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_at(&state, [250.0, 130.0]),
        Some(node),
        "the box is where the transform put it"
    );
    assert_ne!(
        hit_test_canvas_at(&state, [50.0, 30.0]),
        Some(node),
        "and is no longer where it was laid out"
    );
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
        hit_test_canvas_at(&state, [70.0, 80.0]),
        Some(node),
        "a point the turned box covers is a hit, though the laid-out box did not reach it"
    );
    assert_ne!(
        hit_test_canvas_at(&state, [110.0, 35.0]),
        Some(node),
        "a point only the laid-out box covered is not a hit: the pointer goes \
         through the transform rather than being tested against its bounds"
    );
}

#[test]
fn a_transform_carries_the_whole_subtree_with_it() {
    let document = r#"<html><head><style>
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
        hit_test_canvas_at(&state, [65.0, 65.0]),
        Some(inner),
        "a child of a transformed box moves with it"
    );
}

#[test]
fn an_untransformed_clipping_box_confines_its_descendants_where_it_was_laid_out() {
    let (world, entity) = input_canvas(&clip_doc(""), 400, 300);
    let child = node_index(&world, entity, "#child");

    let state = canvas(&world, entity);
    assert_eq!(hit_test_canvas_at(&state, [25.0, 25.0]), Some(child));
    assert_ne!(hit_test_canvas_at(&state, [125.0, 25.0]), Some(child));
}

#[test]
fn a_transformed_clipping_box_confines_its_descendants_where_it_is_drawn() {
    let (mut world, entity) = input_canvas(&clip_doc("transform: translate(100px, 0);"), 400, 300);
    let child = node_index(&world, entity, "#child");

    {
        let state = canvas(&world, entity);
        assert_eq!(
            hit_test_canvas_at(&state, [125.0, 25.0]),
            Some(child),
            "the clip moved with the box that asked for it"
        );
        assert_ne!(
            hit_test_canvas_at(&state, [25.0, 25.0]),
            Some(child),
            "and no longer confines anything where it was laid out"
        );
        assert_ne!(
            hit_test_canvas_at(&state, [175.0, 25.0]),
            Some(child),
            "the child is still cut at the clip's far edge"
        );
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UiDrawList>();
    let scissor = draw_list
        .batches
        .iter()
        .filter_map(|batch| draw_list.scissor(batch))
        .find(|scissor| scissor[2] == 50)
        .expect("the clipping box scissors what the child paints");
    assert_eq!(
        scissor[0], 100,
        "the scissor cuts where the box is drawn, not where it was laid out"
    );
}

#[test]
fn a_subtree_flattened_onto_a_line_cannot_be_pointed_at() {
    let (world, entity) = input_canvas(&clip_doc("scale: 0 1;"), 400, 300);
    let clip = node_index(&world, entity, "#clip");
    let child = node_index(&world, entity, "#child");

    let state = canvas(&world, entity);
    for x in [0.0, 25.0, 125.0] {
        assert_ne!(
            hit_test_canvas_at(&state, [x, 25.0]),
            Some(child),
            "a subtree with no area covers nothing"
        );
        assert_ne!(hit_test_canvas_at(&state, [x, 25.0]), Some(clip));
    }
}

#[test]
fn a_transformed_box_is_drawn_through_a_view_matrix_of_its_own() {
    let (mut world, _entity) = input_canvas(
        &box_doc("background-color: rgb(0, 0, 255); transform: translate(30px, 5px);"),
        400,
        300,
    );
    ui_paint_system(&mut world);

    let drawn: Vec<_> = world
        .resource::<UiDrawList>()
        .batches
        .iter()
        .map(|batch| (batch.transform, batch.view_slot))
        .collect();
    assert_eq!(
        drawn,
        vec![(Some(acacia_ui_style::Transform::translation(30.0, 5.0).matrix()), 1)],
        "the instances stay where they were built and the batch carries the map"
    );

    let overlay = world.resource::<UiOverlayDrawList>();
    let entry = overlay.entries.first().expect("the canvas is drawn");
    assert_eq!(
        entry.view_count, 2,
        "the canvas's own view, and one for the box's transform"
    );
    assert!(
        drawn.iter().all(|(_, slot)| *slot < entry.view_count),
        "a batch only ever samples a view its own canvas owns"
    );
}

#[test]
fn an_untransformed_canvas_asks_for_no_view_beyond_its_own() {
    let (mut world, _entity) =
        input_canvas(&box_doc("background-color: rgb(0, 0, 255);"), 400, 300);
    ui_paint_system(&mut world);

    for batch in &world.resource::<UiDrawList>().batches {
        assert_eq!(batch.transform, None);
        assert_eq!(batch.view_slot, 0);
    }
    let overlay = world.resource::<UiOverlayDrawList>();
    let entry = overlay.entries.first().expect("the canvas is drawn");
    assert_eq!(entry.view_count, 1);
}
