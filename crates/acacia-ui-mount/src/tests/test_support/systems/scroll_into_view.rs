use acacia_ui_api::UIScrollAlignment;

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
pub const INTO_VIEW_CONTENT: &str = r#"<div id="content" style="top: 0; width: 100px; height: 250px;"></div><div id="near" style="top: 10px; width: 100px; height: 20px;"></div><div id="far" style="top: 120px; width: 100px; height: 20px;"></div><div id="last" style="top: 240px; width: 100px; height: 10px;"></div>"#;

/// A 100x50 box a hundred pixels down a 400px column, itself scrolling 200px
/// of content with the target near the bottom of it. Showing `#target` is two
/// boxes' work, and the outer one has room to be wrong with.
pub const NESTED_SCROLL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; }
#outer { top: 0; width: 100px; height: 50px; overflow: scroll; }
#pad { top: 0; width: 100px; height: 400px; }
#inner { top: 100px; width: 100px; height: 50px; overflow: scroll; }
#filler { top: 0; width: 100px; height: 200px; }
#target { top: 150px; width: 100px; height: 20px; }
</style></head><body><div id="outer"><div id="pad"></div><div id="inner"><div id="filler"></div><div id="target"></div></div></div></body></html>"#;

/// The boxes one stream published a scroll for, with the pixels each took.
pub fn published_scrolls(stream: &acacia_events::EngineEventQueue) -> Vec<(acacia_core::Entity, [f32; 2])> {
    stream
        .ui_actions()
        .iter()
        .map(
            |record| match (record.event.what(), record.event.payload.data()) {
                ((UIEventId::Scroll, UIEventPhase::Update), Ok(UIActionPayloadData::Scroll(scroll))) => {
                    (record.node, [scroll.delta_x, scroll.delta_y])
                }
                other => panic!("showing an element publishes scrolls only, got {other:?}"),
            },
        )
        .collect()
}

/// Ask for the element authored as `authored_id` to be shown, and report
/// whether anything moved along with what that published.
pub fn show_element(
    world: &mut World,
    entity: acacia_core::Entity,
    authored_id: &str,
    block: UIScrollAlignment,
    inline: UIScrollAlignment,
) -> (bool, Vec<(acacia_core::Entity, [f32; 2])>) {
    let mut queue = acacia_events::EngineEventQueue::new();
    let moved = with_canvas_mut(world, entity, |world, state| {
        let mut stream = crate::action_events::UIActionSink::new(&mut queue);
        let element = state
            .element_handle(world, authored_id)
            .expect("the test document authors this id");
        crate::try_presentation_scroll_into_view(
            world,
            state,
            Some(&mut stream),
            entity,
            element,
            block,
            inline,
        )
        .expect("a mounted element can be shown")
    });
    (moved, published_scrolls(&queue))
}
