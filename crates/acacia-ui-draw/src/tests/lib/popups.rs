// -----------------------------------------------------------------------
// Popups against a real canvas.
//
// The placement arithmetic is covered where it lives. What is covered here is
// the projection: that the box a popup is drawn in, hit in, and read back as
// is one box; that it is over and outside what it was written among; that it
// takes no space where it was written; and that it is still part of the
// document that holds it, so a subtree taken away takes its popups with it.
// -----------------------------------------------------------------------

use acacia_ui_mount::popup::UIPopupAnchor;

/// The size of each box in [`POPUP_DOC`] that paints, which is how a test
/// names one in the draw list: no two of them are the same size.
const MENU: [f32; 2] = [60.0, 30.0];
const AFTER: [f32; 2] = [10.0, 10.0];
const COVER: [f32; 2] = [200.0, 150.0];

/// Where the one rect of `size` was drawn, and how far into the draw list it
/// is. Order is what a later box being over an earlier one means.
fn drawn(world: &World, size: [f32; 2]) -> (usize, [f32; 2]) {
    let list = world.resource::<UIDrawList>();
    let mut found = None;
    for (index, rect) in list.rect_instances.iter().enumerate() {
        if rect.size == size {
            assert!(found.is_none(), "the document draws one box of each size");
            found = Some((index, rect.position));
        }
    }
    found.unwrap_or_else(|| panic!("a box of {size:?} should be drawn"))
}

/// Whether any box of `size` was drawn at all.
fn was_drawn(world: &World, size: [f32; 2]) -> bool {
    world
        .resource::<UIDrawList>()
        .rect_instances
        .iter()
        .any(|rect| rect.size == size)
}

/// The scissor the batch holding rect `index` carries.
fn scissor_around(world: &World, index: usize) -> Option<[u32; 4]> {
    let list = world.resource::<UIDrawList>();
    let batch = list
        .batches
        .iter()
        .find(|batch| {
            let start = batch.instance_start as usize;
            batch.kind == BatchKind::Rect
                && (start..start + batch.instance_count as usize).contains(&index)
        })
        .expect("every instance drawn is in a batch");
    list.scissor(batch)
}

#[test]
pub(crate) fn an_open_popup_is_placed_against_the_anchor_it_was_given() {
    crate::test_support::an_open_popup_is_placed_against_the_anchor_it_was_given();
}

#[test]
fn a_popup_leaves_its_authored_ancestors_transform_when_it_enters_the_layer() {
    let markup = POPUP_DOC.replace(
        "overflow: hidden;",
        "overflow: hidden; transform: scale(2);",
    );
    let (mut world, entity) = input_canvas(&markup, 200, 200);
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));
    let state = canvas(&world, entity);
    let rect = acacia_ui_mount::systems::coordinates::absolute_layout_rect(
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
fn an_open_popup_is_drawn_over_the_boxes_it_was_written_among() {
    let (mut world, entity) = popup_canvas();

    let (closed_menu, closed_at) = drawn(&world, MENU);
    let (closed_cover, _) = drawn(&world, COVER);
    assert!(
        closed_menu < closed_cover,
        "written first, a closed popup is drawn first, so what is over it \
         covers it"
    );
    assert_eq!(closed_at, [0.0, 0.0], "in the flow it was written in");

    let anchor = node_index(&world, entity, "#anchor");
    open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));

    let (open_menu_index, open_at) = drawn(&world, MENU);
    let (open_cover, _) = drawn(&world, COVER);
    assert!(
        open_menu_index > open_cover,
        "open, it is drawn once the document has been, so it is over every box \
         it was written among rather than under the ones written after it"
    );
    assert_eq!(
        open_at,
        [80.0, 110.0],
        "and it is drawn where it was placed"
    );
    assert_eq!(
        scissor_around(&world, open_menu_index),
        None,
        "outside the clip of the column it was written in, which it is now \
         drawn well past the bottom of"
    );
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
    let menu = open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));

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
fn an_open_popup_takes_no_space_where_it_was_written() {
    let (mut world, entity) = popup_canvas();
    let after = node_index(&world, entity, "#after");

    assert_eq!(
        node_layout(&world, entity, after).y,
        30.0,
        "closed, the popup is a box in its column's flow and its sibling \
         follows it"
    );

    let anchor = node_index(&world, entity, "#anchor");
    open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));

    assert_eq!(
        node_layout(&world, entity, after).y,
        0.0,
        "open, it is positioned rather than laid out among its siblings, so \
         the flow closes over the space it held"
    );
    assert_eq!(
        drawn(&world, AFTER).1,
        [0.0, 0.0],
        "which is where it is drawn"
    );
    assert_eq!(
        drawn(&world, MENU).1,
        [80.0, 110.0],
        "and leaving the flow does not resize the popup: it is the box it was \
         authored as, somewhere else"
    );
}

#[test]
fn a_popup_anchored_to_a_point_opens_at_it() {
    let (mut world, entity) = popup_canvas();
    open_menu(&mut world, entity, UIPopupAnchor::Point([10.0, 40.0]));

    assert_eq!(
        drawn(&world, MENU).1,
        [10.0, 40.0],
        "a point is a box of no size, so below it is at it: what a popup opened \
         where a pointer was has to anchor to, once the pointer has moved on"
    );
}

#[test]
fn a_popup_inside_a_subtree_the_document_took_away_is_not_shown() {
    let (mut world, entity) = popup_canvas();
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));
    let column = node_index(&world, entity, "#column");

    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .live_node_mut(column)
        .unwrap()
        .set_visible(false);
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

#[test]
fn modal_dialog_draws_backdrop_behind_dialog_and_above_document() {
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
        #page { width: 120px; height: 50px; background-color: #008000; }
        #dlg { width: 60px; height: 30px; padding: 0; border: 0; background-color: #0000ff; }
        #dlg::backdrop { background-color: rgba(255, 0, 0, 0.5); }
        #hidden-bd { width: 50px; height: 25px; padding: 0; border: 0; background-color: #00ffff; }
        #hidden-bd::backdrop { display: none; }
    </style></head><body>
        <div id="page"></div>
        <dialog id="dlg"></dialog>
        <dialog id="hidden-bd"></dialog>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 100);
    let dlg_id = canvas(&world, entity).element_handle("dlg").unwrap();
    let hidden_id = canvas(&world, entity).element_handle("hidden-bd").unwrap();
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        acacia_ui_mount::try_presentation_open_modal(state, None, entity, dlg_id, None).unwrap();
    }
    popup_frame(&mut world);

    let (page_idx, _) = drawn(&world, [120.0, 50.0]);
    let (backdrop_idx, backdrop_pos) = drawn(&world, [200.0, 100.0]);
    let (dialog_idx, dialog_pos) = drawn(&world, [60.0, 30.0]);
    assert!(page_idx < backdrop_idx && backdrop_idx < dialog_idx);
    assert_eq!(backdrop_pos, [0.0, 0.0]);
    assert_eq!(dialog_pos, [70.0, 35.0], "unanchored modal dialog centers in 200x100");
    let backdrop_rect = world.resource::<UIDrawList>().rect_instances[backdrop_idx];
    assert!((backdrop_rect.color[0] - 1.0).abs() < 1e-3 && (backdrop_rect.color[3] - 0.5).abs() < 1e-3);

    // Non-modal dialog draws no backdrop.
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let dlg = state.resolve(dlg_id).unwrap();
        state.close_popup(dlg);
        acacia_ui_mount::try_presentation_open_popup(state, None, entity, dlg_id, None).unwrap();
    }
    popup_frame(&mut world);
    assert!(!was_drawn(&world, [200.0, 100.0]), "non-modal dialog has no backdrop");

    // `::backdrop { display: none; }` suppresses drawing.
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let dlg = state.resolve(dlg_id).unwrap();
        state.close_popup(dlg);
        acacia_ui_mount::try_presentation_open_modal(state, None, entity, hidden_id, None).unwrap();
    }
    popup_frame(&mut world);
    assert!(!was_drawn(&world, [200.0, 100.0]), "display:none backdrop is not drawn");
}
