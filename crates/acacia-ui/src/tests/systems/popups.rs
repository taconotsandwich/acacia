// -----------------------------------------------------------------------
// Popups against a real canvas.
//
// The placement arithmetic is covered where it lives. What is covered here is
// the projection: that the box a popup is drawn in, hit in, and read back as
// is one box; that it is over and outside what it was written among; that it
// takes no space where it was written; and that it is still part of the
// document that holds it, so a subtree taken away takes its popups with it.
// -----------------------------------------------------------------------

use acacia_ui_api::{
    UiLengthPercentage, UiLengthPercentageUnit, UiPopupAlignment, UiPopupPlacement, UiPopupSide,
};

use crate::popup::{OpenPopup, UiPopupAnchor};

/// `#menu` is written first, inside a clipped column, so everything about a
/// popup that is not a projection is visible in what it does: closed it is
/// drawn under `#cover` and takes 30 pixels of the column's flow, and it is
/// cut off at the column's own edge. `#anchor` is what it opens against, and
/// `#cover` is 200x150 so that it lies over where the popup opens.
const POPUP_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#column {
  position: absolute; left: 0; top: 0;
  width: 200px; height: 40px;
  display: flex; flex-direction: column;
  overflow: hidden;
}
#menu { width: 60px; height: 30px; background-color: #000080; }
#after { width: 10px; height: 10px; background-color: #008000; }
#anchor { position: absolute; left: 80px; top: 90px; width: 40px; height: 20px; background-color: #800000; }
#cover { position: absolute; left: 0; top: 0; width: 200px; height: 150px; background-color: #808000; }
</style></head><body>
  <div id="column"><div id="menu"></div><div id="after"></div></div>
  <div id="anchor"></div>
  <div id="cover"></div>
</body></html>"#;

/// Below the anchor, against its start edge, hard against it.
const BELOW: UiPopupPlacement = UiPopupPlacement {
    side: UiPopupSide::Bottom,
    alignment: UiPopupAlignment::Start,
    offset: UiLengthPercentage {
        value: 0.0,
        unit: UiLengthPercentageUnit::Px,
    },
};

/// The size of each box in [`POPUP_DOC`] that paints, which is how a test
/// names one in the draw list: no two of them are the same size.
const MENU: [f32; 2] = [60.0, 30.0];
const AFTER: [f32; 2] = [10.0, 10.0];
const COVER: [f32; 2] = [200.0, 150.0];

/// A canvas holding [`POPUP_DOC`], placed and painted once.
fn popup_canvas() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(POPUP_DOC, 200, 200);
    ui_popup_placement_system(&mut world);
    ui_paint_system(&mut world);
    (world, entity)
}

/// Everything a frame does after a popup opened or closed, in schedule order:
/// the styles the change made stale, the layout those change, the placement
/// that reads the settled boxes, and the paint that draws the answer.
fn popup_frame(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_popup_placement_system(world);
    ui_paint_system(world);
}

/// Open `#menu` against `anchor` and run the frame that shows it.
fn open_menu(world: &mut World, entity: acacia_core::Entity, anchor: UiPopupAnchor) -> u32 {
    let menu = node_index(world, entity, "#menu");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .open_popup(menu, anchor, BELOW, crate::UiPopupBehavior::default());
    popup_frame(world);
    menu
}

/// Where the one rect of `size` was drawn, and how far into the draw list it
/// is. Order is what a later box being over an earlier one means.
fn drawn(world: &World, size: [f32; 2]) -> (usize, [f32; 2]) {
    let list = world.resource::<UiDrawList>();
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
        .resource::<UiDrawList>()
        .rect_instances
        .iter()
        .any(|rect| rect.size == size)
}

/// The scissor the batch holding rect `index` carries.
fn scissor_around(world: &World, index: usize) -> Option<[u32; 4]> {
    let list = world.resource::<UiDrawList>();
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
fn an_open_popup_is_placed_against_the_anchor_it_was_given() {
    let (mut world, entity) = popup_canvas();
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));

    let state = canvas(&world, entity);
    assert_eq!(
        state.popups.entry(menu).and_then(OpenPopup::origin),
        Some([80.0, 110.0]),
        "the anchor spans 80..120 across and 90..110 down, so below it and \
         against its start edge is (80, 110)"
    );
    assert_eq!(
        state.popups.entry(menu).map(OpenPopup::side),
        Some(UiPopupSide::Bottom),
        "with room below the anchor there is nothing to flip away from"
    );

    let rect = crate::systems::coordinates::absolute_layout_rect(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        menu,
    )
    .expect("a mounted popup has a box");
    assert_eq!(
        [rect.x, rect.y, rect.width, rect.height],
        [80.0, 110.0, 60.0, 30.0],
        "and the rect anything reads back is that placement: there is one \
         answer to where a box is, so a caller cannot be told a different one \
         from what is drawn"
    );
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
    open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));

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
    open_menu(&mut world, entity, UiPopupAnchor::Element(anchor));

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
    open_menu(&mut world, entity, UiPopupAnchor::Point([10.0, 40.0]));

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
