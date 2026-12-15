

use acacia_ui_api::UiScrollAlignment;
#[test]
fn each_alignment_puts_the_element_where_it_names() {
    // The row runs from 120 to 140 in a fifty-pixel viewport: at the start it
    // is the top edge, at the end the bottom one, and centred it is fifteen
    // pixels of room either side.
    for (alignment, offset) in [
        (UiScrollAlignment::Start, 120.0),
        (UiScrollAlignment::Center, 105.0),
        (UiScrollAlignment::End, 90.0),
    ] {
        let (mut world, entity) = scroll_canvas("", INTO_VIEW_CONTENT);

        let (moved, _) = show_element(&mut world, entity, "far", alignment, alignment);
        assert!(moved, "a row below what is shown has to be scrolled to");
        assert_eq!(
            offset_of(&world, entity, "#viewport"),
            [0.0, offset],
            "{alignment:?} puts the row where it says"
        );
    }
}

#[test]
fn an_alignment_asking_past_the_content_stops_at_the_end_of_it() {
    let (mut world, entity) = scroll_canvas("", INTO_VIEW_CONTENT);

    // The last row starts ten pixels from the end, so there is no offset that
    // puts it at the top edge. A box scrolls as far as it has content for.
    let (moved, _) = show_element(
        &mut world,
        entity,
        "last",
        UiScrollAlignment::Start,
        UiScrollAlignment::Start,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 200.0]);
}

#[test]
fn the_block_axis_runs_down_the_page_and_the_inline_axis_across_it() {
    let content = r#"<div id="content" style="top: 0; left: 0; width: 200px; height: 200px;"></div><div id="corner" style="top: 120px; left: 120px; width: 20px; height: 20px;"></div>"#;
    let (mut world, entity) = scroll_canvas("width: 50px; height: 50px;", content);

    // Down the page to the start edge, across it to the end edge: an axis pair
    // written the other way round would land at [120, 90] instead.
    let (moved, _) = show_element(
        &mut world,
        entity,
        "corner",
        UiScrollAlignment::Start,
        UiScrollAlignment::End,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [90.0, 120.0]);
}

#[test]
fn every_box_out_to_the_root_shows_the_one_below_it() {
    let (mut world, entity) = input_canvas(NESTED_SCROLL_DOC, 200, 200);

    let (moved, _) = show_element(
        &mut world,
        entity,
        "target",
        UiScrollAlignment::Start,
        UiScrollAlignment::Start,
    );
    assert!(moved);
    assert_eq!(
        offset_of(&world, entity, "#inner"),
        [0.0, 150.0],
        "the box holding the element puts the element at its top edge"
    );
    assert_eq!(
        offset_of(&world, entity, "#outer"),
        [0.0, 100.0],
        "the box above it puts the box that just moved at its top edge, not \
         the element that is now inside it"
    );
}

#[test]
fn each_box_that_moved_publishes_the_pixels_it_took() {
    let (mut world, entity) = input_canvas(NESTED_SCROLL_DOC, 200, 200);
    let inner = node_index(&world, entity, "#inner");
    let outer = node_index(&world, entity, "#outer");

    let (_, published) = show_element(
        &mut world,
        entity,
        "target",
        UiScrollAlignment::Start,
        UiScrollAlignment::Start,
    );
    assert_eq!(
        published,
        vec![(inner, [0.0, 150.0]), (outer, [0.0, 100.0])],
        "a box that scrolled reports it, in the order the boxes were scrolled"
    );
}

#[test]
fn nearest_alignment_scrolls_only_when_the_element_crosses_an_edge() {
    let (mut world, entity) = scroll_canvas("", INTO_VIEW_CONTENT);

    let (moved, _) = show_element(
        &mut world,
        entity,
        "far",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 90.0]);

    let viewport = node_index(&world, entity, "#viewport");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        crate::systems::scroll::scroll_to(state, viewport, [0.0, 100.0]).unwrap();
    }
    let (moved_inside, _) = show_element(
        &mut world,
        entity,
        "far",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(!moved_inside, "an element already inside the snapport does not scroll");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 100.0]);
}
