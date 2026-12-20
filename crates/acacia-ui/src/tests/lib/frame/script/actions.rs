// -----------------------------------------------------------------------
// UI events: recorded on EngineEventQueue, decoded as owned UIEvent values
// -----------------------------------------------------------------------

use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIEventId, UIEventKey, UIEventPhase, UIPropertyId,
};

use acacia_ui_mount::action_events::UI_RETAINED_ACTION_FRAMES;

/// Report one click on the stream the way the input pass reports one.
fn push_click(world: &mut World, canvas: Entity, source: UIElementId) {
    let pushed = world.resource_mut::<acacia_events::EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UIActionSource {
            node: 0,
            element: source,
            ..Default::default()
        },
        WINDOW,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts())),
    );
    assert!(pushed, "the stream accepts a well-formed action");
}

/// Report one text change carrying `text`.
fn push_text(world: &mut World, canvas: Entity, source: UIElementId, text: &str) {
    let queue = world.resource_mut::<acacia_events::EngineEventQueue>();
    let mut sink = acacia_ui_mount::action_events::UIActionSink::new(queue);
    let text = sink.push_text(text).expect("the frame arena holds the text");
    let pushed = sink.push(
        canvas,
        acacia_ui_mount::UIActionSource {
            node: 0,
            element: source,
            ..Default::default()
        },
        WINDOW,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text))),
    );
    assert!(pushed, "the stream accepts a well-formed action");
}

/// Decoded UI events retained on the engine event queue.
fn published(world: &World) -> Vec<UIEvent> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_events_since(0, None)
        .1
}

#[test]
fn row_context_survives_retirement_of_the_producing_frame() {
    let (mut world, canvas) = world(CONTROLS);
    let source = element(&world, canvas, "go");
    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    let queue = world.resource_mut::<acacia_events::EngineEventQueue>();
    let mut sink = acacia_ui_mount::action_events::UIActionSink::new(queue);
    let text = sink.push_text("new value").unwrap();
    assert!(sink.push(
        canvas,
        acacia_ui_mount::UIActionSource {
            node: 0,
            element: source,
            authored_id: "field-value".to_owned(),
            collection: Some((
                source,
                acacia_ui_mount::UISelectionKey::Text("row-before-recycle".to_owned())
            )),
            ..Default::default()
        },
        WINDOW,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text)))
    ));
    let events = published(&world);
    for _ in 0..UI_RETAINED_ACTION_FRAMES + 1 {
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    }
    assert_eq!(events[0].authored_id(), "field-value");
    assert_eq!(
        events[0].collection_key(),
        Some(&acacia_ui_api::presentation::UICollectionKey::Text(
            "row-before-recycle".to_owned()
        ))
    );
    assert_eq!(events[0].collection_view(), Some(source));
    assert_eq!(
        events[0].as_input().map(|input| &input.value),
        Some(&acacia_ui_api::presentation::UIValue::Text("new value".to_owned()))
    );
}
