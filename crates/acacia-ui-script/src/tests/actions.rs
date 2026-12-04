/// Report one click on the stream the way the input pass reports one.
fn push_click(world: &mut World, canvas: Entity, source: UiElementId) {
    let pushed = world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UiActionSource {
            node: 0,
            element: source,
            ..Default::default()
        },
        WINDOW,
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts())),
    );
    assert!(pushed, "the stream accepts a well-formed action");
}

/// The actions a script's `Update` would read this frame.
fn published(world: &World) -> Vec<UiActionEvent> {
    world
        .read_events::<UiActionEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default()
}

#[test]
fn the_publish_pass_is_quiet_in_a_world_that_never_registered_the_event() {
    // What a host looks like with the UI package present and the scripting one
    // absent: the stream exists and produces actions, and nothing registered
    // the event they would be delivered as.
    let mut world = World::new();
    world.insert_resource(EngineEventQueue::new());
    world.insert_resource(UiScriptActionCursor::new());
    world.resource_mut::<EngineEventQueue>().begin_frame();
    push_click(&mut world, Entity::new(1, 1), UiElementId::NONE);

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

#[test]
fn an_action_is_published_once_in_the_frame_that_produced_it() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    frame(&mut world);

    // The early half of a frame: input reports a click, then the publish pass.
    world.swap_events();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    push_click(&mut world, canvas, go);
    ui_script_action_publish_system(&mut world);

    let produced = world.resource::<EngineEventQueue>().frame();
    assert_eq!(produced, 3, "the click is reported on the third frame");
    let events = published(&world);
    assert_eq!(events.len(), 1, "the frame's own action is readable in it");
    assert_eq!(events[0].what(), (UiEventId::Click, UiEventPhase::End));
    assert_eq!(events[0].source(), go);
    assert_eq!(events[0].canvas, canvas);
    assert_eq!(events[0].window(), WINDOW);
    assert_eq!(
        events[0].frame(),
        produced,
        "an action carries the frame that produced it"
    );
    assert_eq!(
        world.resource::<UiScriptActionCursor>().cursor().get(),
        events[0].sequence() + 1,
        "the cursor moves past what was published"
    );
    assert_eq!(world.resource::<UiScriptActionCursor>().overrun(), None);

    frame(&mut world);
    assert!(
        published(&world).is_empty(),
        "the stream still retains the click, but this consumer read past it"
    );
}
