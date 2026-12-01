use acacia_ui_mount::UiActionQueueExt;
use acacia_ui_api::{UiActionModifiers, UiActionPayload, UiActionPayloadData, UiEventId, UiEventPhase};

#[test]
fn the_publish_pass_is_quiet_in_a_world_that_never_registered_the_event() {
    // What a host looks like with the UI package present and the scripting one
    // absent: the stream exists and produces actions, and nothing registered
    // the event they would be delivered as.
    let mut world = World::new();
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(UiScriptActionCursor::new());
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    let pushed = world.resource_mut::<acacia_events::EngineEventQueue>().push_ui_action(
        Entity::new(1, 1),
        acacia_ui_mount::UiActionSource {
            node: 0,
            element: UiElementId::NONE,
            ..Default::default()
        },
        WINDOW,
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts())),
    );
    assert!(pushed);

    ui_script_action_publish_system(&mut world);

    assert!(
        world.read_events::<UiActionEvent>().is_none(),
        "an unregistered event is the absence of a consumer, and publishing \
         into one is skipped rather than attempted"
    );
    assert_eq!(
        world.resource::<UiScriptActionCursor>().cursor().get(),
        0,
        "and the cursor is left where it was, so a host that registers the \
         event later still reads what the stream retained"
    );
}
