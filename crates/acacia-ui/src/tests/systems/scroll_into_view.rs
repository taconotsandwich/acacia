use acacia_ui_api::UiScrollAlignment;

// -----------------------------------------------------------------------
// Scroll into view.
//
// Bringing an element into sight is the boxes above it scrolling, not the
// element moving: each alignment names where in a viewport the element comes
// to rest, and every box out to the root shows the one below it. These cover
// where each alignment lands, what the end of the content does to it, which
// boxes take part, and what that publishes.
// -----------------------------------------------------------------------

/// Rows at known offsets inside a 100x50 box scrolling 250px of content:
/// `#near` is shown at rest, `#far` is a long way below it, and `#last` sits
/// against the end where there is not a viewport of room left.
const INTO_VIEW_CONTENT: &str = r#"<div id="content" style="top: 0; width: 100px; height: 250px;"></div><div id="near" style="top: 10px; width: 100px; height: 20px;"></div><div id="far" style="top: 120px; width: 100px; height: 20px;"></div><div id="last" style="top: 240px; width: 100px; height: 10px;"></div>"#;

/// A 100x50 box a hundred pixels down a 400px column, itself scrolling 200px
/// of content with the target near the bottom of it. Showing `#target` is two
/// boxes' work, and the outer one has room to be wrong with.
const NESTED_SCROLL_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; }
#outer { top: 0; width: 100px; height: 50px; overflow: scroll; }
#pad { top: 0; width: 100px; height: 400px; }
#inner { top: 100px; width: 100px; height: 50px; overflow: scroll; }
#filler { top: 0; width: 100px; height: 200px; }
#target { top: 150px; width: 100px; height: 20px; }
</style></head><body><div id="outer"><div id="pad"></div><div id="inner"><div id="filler"></div><div id="target"></div></div></div></body></html>"#;

/// The boxes one stream published a scroll for, with the pixels each took.
fn published_scrolls(stream: &UiActionStream) -> Vec<(u32, [f32; 2])> {
    stream
        .iter()
        .map(
            |record| match (record.event.what(), record.event.payload.data()) {
                ((UiEventId::Scroll, UiEventPhase::Update), Ok(UiActionPayloadData::Scroll(scroll))) => {
                    (record.node, [scroll.delta_x, scroll.delta_y])
                }
                other => panic!("showing an element publishes scrolls only, got {other:?}"),
            },
        )
        .collect()
}

/// Ask for the element authored as `authored_id` to be shown, and report
/// whether anything moved along with what that published.
fn show_element(
    world: &mut World,
    entity: acacia_core::Entity,
    authored_id: &str,
    block: UiScrollAlignment,
    inline: UiScrollAlignment,
) -> (bool, Vec<(u32, [f32; 2])>) {
    let mut stream = UiActionStream::new();
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).expect("the canvas is mounted");
    let element = state
        .element_handle(authored_id)
        .expect("the test document authors this id");
    let moved = crate::try_presentation_scroll_into_view(
        state,
        Some(&mut stream),
        entity,
        element,
        block,
        inline,
    )
    .expect("a mounted element can be shown");
    (moved, published_scrolls(&stream))
}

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
fn nearest_moves_as_little_as_it_takes_and_nothing_when_it_is_already_shown() {
    let (mut world, entity) = scroll_canvas("", INTO_VIEW_CONTENT);

    // Between the two edges with room on both sides: an element that is
    // already being shown is shown, and neither edge pulls it. This is what
    // makes keeping the focus visible cheap enough to ask for on every move.
    let (moved, published) = show_element(
        &mut world,
        entity,
        "near",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(!moved, "nothing has to move to show what is already shown");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
    assert_eq!(published, Vec::new());

    // Below what is shown: up to the bottom edge, not the top one.
    let (moved, _) = show_element(
        &mut world,
        entity,
        "far",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 90.0]);

    // Above what is shown: down to the top edge, the other way round.
    wheel_at(&mut world, [20.0, 20.0], [0.0, -30.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 120.0]);
    let (moved, _) = show_element(
        &mut world,
        entity,
        "near",
        UiScrollAlignment::Nearest,
        UiScrollAlignment::Nearest,
    );
    assert!(moved);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);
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
