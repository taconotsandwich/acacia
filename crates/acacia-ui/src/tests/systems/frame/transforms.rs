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
