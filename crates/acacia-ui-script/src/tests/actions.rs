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
        world.resource::<UiScriptActionCursor>().cursor().value(),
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
        world.resource::<UiScriptActionCursor>().cursor().value(),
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

#[test]
fn script_action_event_exposes_dispatch_phase_edited_and_wheel_payload() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    frame(&mut world);

    world.swap_events();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    let wheel = acacia_ui_api::UiActionWheel {
        facts: facts(),
        delta_x: -1.5,
        delta_y: 2.5,
        delta_mode: acacia_ui_api::UiWheelDeltaMode::Line,
        reserved: acacia_ui_api::UiReserved32::ZERO,
    };
    let pushed = world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UiActionSource {
            node: 0,
            element: go,
            ..Default::default()
        },
        WINDOW,
        UiEventId::Wheel.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Wheel(wheel)),
    );
    assert!(pushed);
    let text_prop = acacia_ui_api::UiPropertyId::TEXT;
    let pushed = world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UiActionSource {
            node: 0,
            element: go,
            ..Default::default()
        },
        WINDOW,
        acacia_ui_api::UiEventKey::input(text_prop),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(acacia_ui_api::UiValue::none())),
    );
    assert!(pushed);
    ui_script_action_publish_system(&mut world);

    let events = published(&world);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].what(), (UiEventId::Wheel, UiEventPhase::End));
    assert_eq!(events[0].dispatch_phase(), acacia_ui_api::UiDispatchPhase::Target);
    assert_eq!(events[0].edited(), None);
    assert_eq!(events[0].payload(), Some(UiActionPayloadData::Wheel(wheel)));

    assert_eq!(events[1].what(), (UiEventId::Input, UiEventPhase::End));
    assert_eq!(events[1].edited(), Some(text_prop));
    assert_eq!(events[1].changed(), None);
}

#[test]
fn script_action_event_exposes_subject_and_copied_text_payload() {
    let (mut world, canvas) = world(CONTROLS);
    let field = element(&world, canvas, "field");
    frame(&mut world);

    world.swap_events();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    {
        let mut sink = acacia_ui_mount::action_events::UiActionSink::new(world.resource_mut::<EngineEventQueue>());
        let text = sink.push_text("updated").expect("arena holds text");
        let pushed = sink.push(
            canvas,
            acacia_ui_mount::UiActionSource {
                node: 0,
                element: field,
                ..Default::default()
            },
            WINDOW,
            acacia_ui_api::UiEventKey::change(UiPropertyId::TEXT),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Value(acacia_ui_api::UiValue::text(text))),
        );
        assert!(pushed);
    }
    ui_script_action_publish_system(&mut world);

    let events = published(&world);
    assert_eq!(events.len(), 1);
    assert_ne!(UiPropertyId::TEXT.value(), 0);
    assert_eq!(events[0].subject(), UiPropertyId::TEXT.value());
    assert_eq!(events[0].text(), Some("updated"));
}

#[test]
fn script_action_event_copies_drag_payload_value_into_its_arena() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    frame(&mut world);

    world.swap_events();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    {
        let mut sink = acacia_ui_mount::action_events::UiActionSink::new(world.resource_mut::<EngineEventQueue>());
        let dragged = sink.push_text("dragged-item").expect("arena holds drag payload");
        let pushed = sink.push(
            canvas,
            acacia_ui_mount::UiActionSource {
                node: 0,
                element: go,
                authored_id: "dragger".to_owned(),
                ..Default::default()
            },
            WINDOW,
            UiEventId::Drag.at(UiEventPhase::Start),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Drag(acacia_ui_api::UiActionDrag {
                source: go,
                target: acacia_ui_api::UiOptionElementId::none(),
                facts: facts(),
                value: acacia_ui_api::UiValue::text(dragged),
            })),
        );
        assert!(pushed);
    }
    ui_script_action_publish_system(&mut world);

    let events = published(&world);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].authored_id(), "dragger");
    let Some(UiActionPayloadData::Drag(drag)) = events[0].payload() else {
        panic!("expected drag payload");
    };
    let Ok(UiValueData::Text(text)) = drag.value.data() else {
        panic!("expected text drag value");
    };
    assert_eq!(arena_str(events[0].arena(), text), Some("dragged-item"));
}

#[test]
fn ui_event_prevent_default_cancels_active_cancelable_dispatch() {
    use acacia_ui_api::{
        UiActionEvent as CanonicalAction, UiDispatchOutcome, UiListenerCall, UiListenerId, UiListenerOptions,
    };

    let (world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let action = CanonicalAction::new(
        1,
        1,
        WINDOW,
        go,
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts())),
    )
    .expect("click action builds");
    let mut outcome = UiDispatchOutcome::default();
    let call = UiListenerCall {
        listener: UiListenerId::default(),
        options: UiListenerOptions {
            capture: false.into(),
            passive: false.into(),
            once: false.into(),
        },
        action,
        arena: &[],
    };
    let mut event = UiEvent::new(&world, call, &mut outcome).expect("listener event constructs");
    assert!(!event.default_prevented());
    event.prevent_default();
    assert!(event.default_prevented());
    assert!(outcome.default_prevented);
}
