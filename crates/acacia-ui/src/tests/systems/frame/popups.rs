// -----------------------------------------------------------------------
// Popups against a real canvas.
//
// The placement arithmetic is covered where it lives. What is covered here is
// the projection: that the box a popup is drawn in, hit in, and read back as
// is one box; that it is over and outside what it was written among; that it
// takes no space where it was written; and that it is still part of the
// document that holds it, so a subtree taken away takes its popups with it.
// -----------------------------------------------------------------------


use crate::popup::{UiPopupAnchor};

/// Whether any box of `size` was drawn at all.
fn was_drawn(world: &World, size: [f32; 2]) -> bool {
    world
        .resource::<UiDrawList>()
        .rect_instances
        .iter()
        .any(|rect| rect.size == size)
}

#[test]
fn a_popup_leaves_its_authored_ancestors_transform_when_it_enters_the_layer() {
    let markup = POPUP_DOC.replace(
        "overflow: hidden;",
        "overflow: hidden; transform: scale(2);",
    );
    let (mut world, entity) = input_canvas(&markup, 200, 200);
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));
    let state = canvas(&world, entity);
    let rect = crate::systems::coordinates::absolute_layout_rect(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        menu,
    )
    .expect("the popup has a layout box");
    assert_eq!(
        [rect.x, rect.y, rect.width, rect.height],
        [80.0, 110.0, 60.0, 30.0]
    );
    assert_eq!(hit_test_canvas_at(&state, [90.0, 120.0]), Some(menu));
    assert_eq!(drawn(&world, MENU).1, [80.0, 110.0]);
}

#[test]
fn an_open_popup_is_hit_before_the_boxes_it_covers() {
    let (mut world, entity) = popup_canvas();
    let cover = node_index(&world, entity, "#cover");

    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [100.0, 120.0]),
        Some(cover),
        "closed, nothing of the popup is there: the point is 80 pixels below \
         the column that holds it and clipped out of it besides"
    );

    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));

    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [100.0, 120.0]),
        Some(menu),
        "open, the popup is over the box that covers it and outside the clip \
         it was written inside, so the pointer reaches it"
    );
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [100.0, 20.0]),
        Some(cover),
        "and the place it used to be is the document's again"
    );
}

#[test]
fn a_popup_inside_a_subtree_the_document_took_away_is_not_shown() {
    let (mut world, entity) = popup_canvas();
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));
    let column = node_index(&world, entity, "#column");

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .set_visible_at(column, false);
    popup_frame(&mut world);

    assert!(
        !was_drawn(&world, MENU),
        "a popup is projected out of its author's flow and not out of its \
         author's document, so a subtree that is not showing takes the popups \
         opened inside it with it"
    );
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [100.0, 120.0]),
        Some(menu),
        "and what is not drawn is not pointed at"
    );
}
