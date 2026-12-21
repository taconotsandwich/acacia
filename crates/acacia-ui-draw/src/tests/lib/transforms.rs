// A transform never moves a box in the layout tree: the box is laid out where
// its ancestors put it, and the whole subtree is mapped afterwards. These
// tests pin what an author writes reaching everything that answers in canvas
// space -- the rect a binding asks for, the pointer, the scissor and the draw
// list -- and reaching it as a matrix rather than as a moved rectangle, so a
// turned box is pointed at and drawn where it is, rather than anywhere inside
// its bounds.

#[test]
fn a_transformed_clipping_box_confines_its_descendants_where_it_is_drawn() {
    let (mut world, entity) = input_canvas(&clip_doc("transform: translate(100px, 0);"), 400, 300);
    let child = node_index(&world, entity, "#child");

    {
        let state = canvas(&world, entity);
        assert_eq!(
            hit_test_canvas_at(&world, &state, [125.0, 25.0]),
            Some(child),
            "the clip moved with the box that asked for it"
        );
        assert_ne!(
            hit_test_canvas_at(&world, &state, [25.0, 25.0]),
            Some(child),
            "and no longer confines anything where it was laid out"
        );
        assert_ne!(
            hit_test_canvas_at(&world, &state, [175.0, 25.0]),
            Some(child),
            "the child is still cut at the clip's far edge"
        );
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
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
fn a_transformed_box_is_drawn_through_a_view_matrix_of_its_own() {
    let (mut world, _entity) = input_canvas(
        &box_doc("background-color: rgb(0, 0, 255); transform: translate(30px, 5px);"),
        400,
        300,
    );
    ui_paint_system(&mut world);

    let drawn: Vec<_> = world
        .resource::<UIDrawList>()
        .batches
        .iter()
        .map(|batch| (batch.transform, batch.view_slot))
        .collect();
    assert_eq!(
        drawn,
        vec![(Some(acacia_ui_style::Transform::translation(30.0, 5.0).matrix()), 1)],
        "the instances stay where they were built and the batch carries the map"
    );

    let overlay = world.resource::<UIOverlayDrawList>();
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

    for batch in &world.resource::<UIDrawList>().batches {
        assert_eq!(batch.transform, None);
        assert_eq!(batch.view_slot, 0);
    }
    let overlay = world.resource::<UIOverlayDrawList>();
    let entry = overlay.entries.first().expect("the canvas is drawn");
    assert_eq!(entry.view_count, 1);
}
