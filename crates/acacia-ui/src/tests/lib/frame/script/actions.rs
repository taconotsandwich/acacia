// -----------------------------------------------------------------------
// Actions: published in the producing frame, read by cursor, never drained
// -----------------------------------------------------------------------

use acacia_ui_api::{
    UiActionModifiers, UiActionPayload, UiActionPayloadData, UiEventId, UiEventKey, UiEventPhase,
    UiPropertyId,
};

use acacia_ui_mount::action_events::UI_RETAINED_ACTION_FRAMES;

/// Report one action on the stream the way the input pass reports one.
fn push_click(world: &mut World, canvas: Entity, source: UiElementId) {
    let pushed = world.resource_mut::<acacia_events::EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UIActionSource {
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

/// Report one text action carrying `text`.
fn push_text(world: &mut World, canvas: Entity, source: UiElementId, text: &str) {
    let queue = world.resource_mut::<acacia_events::EngineEventQueue>();
    let mut sink = acacia_ui_mount::action_events::UIActionSink::new(queue);
    let text = sink
        .push_text(text)
        .expect("the frame arena holds the text");
    let pushed = sink.push(
        canvas,
        acacia_ui_mount::UIActionSource {
            node: 0,
            element: source,
            ..Default::default()
        },
        WINDOW,
        UiEventKey::change(UiPropertyId::TEXT),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(UiValue::text(text))),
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
        UiEventKey::change(UiPropertyId::TEXT),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(UiValue::text(text)))
    ));
    ui_script_action_publish_system(&mut world);
    let events = published(&world);
    for _ in 0..UI_RETAINED_ACTION_FRAMES + 1 {
        early(&mut world);
    }
    assert_eq!(events[0].authored_id(), "field-value");
    assert_eq!(events[0].item_text_key(), Some("row-before-recycle"));
    assert_eq!(events[0].action.collection_view.get(), Some(source));
    assert_eq!(events[0].text(), Some("new value"));
}

/// Run the early half of a frame, so a test can read what a script's `Update`
/// would read before the frame's later passes run.
fn early(world: &mut World) {
    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(world);
    ui_frame_context_system(world);
    ui_script_action_publish_system(world);
}

#[test]
fn an_action_produced_this_frame_is_readable_in_this_frame() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");

    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    push_click(&mut world, canvas, go);
    ui_script_action_publish_system(&mut world);

    let events = published(&world);
    assert_eq!(events.len(), 1, "the frame's own action is readable in it");
    assert_eq!(events[0].what(), (UiEventId::Click, UiEventPhase::End));
    assert_eq!(events[0].source(), go);
    assert_eq!(events[0].canvas, canvas);
    assert_eq!(events[0].window(), WINDOW);
    assert_eq!(
        events[0].frame(),
        world.resource::<acacia_events::EngineEventQueue>().frame(),
        "an action carries the frame that produced it"
    );
}

#[test]
fn an_action_is_published_once_and_the_cursor_does_not_rewind() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");

    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    push_click(&mut world, canvas, go);
    ui_script_action_publish_system(&mut world);
    assert_eq!(published(&world).len(), 1);

    early(&mut world);
    assert!(
        published(&world).is_empty(),
        "the stream still retains the action, but this consumer has already \
         read past it: a read is by cursor, not a drain"
    );
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .any(|record| record.event.source == go),
        "reading did not drain the producing frame's arena"
    );
}

#[test]
fn several_actions_arrive_in_the_order_the_stream_produced_them() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let switch = element(&world, canvas, "switch");

    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    push_click(&mut world, canvas, go);
    push_click(&mut world, canvas, switch);
    ui_script_action_publish_system(&mut world);

    let events = published(&world);
    let sources: Vec<UiElementId> = events.iter().map(UiActionEvent::source).collect();
    assert_eq!(sources, [go, switch]);
    assert!(
        events[0].sequence() < events[1].sequence(),
        "the stream's total order is the order they are read in"
    );
}

#[test]
fn an_action_carries_its_text_in_an_arena_of_its_own() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    world.swap_events();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    push_text(&mut world, canvas, caption, "typed");
    ui_script_action_publish_system(&mut world);

    let action = published(&world).remove(0);
    assert_eq!(action.text(), Some("typed"));

    // Retire the producing frame: the stream's retention is bounded, so the
    // arena the action was copied out of is gone after enough frames.
    for _ in 0..=UI_RETAINED_ACTION_FRAMES {
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    }
    assert!(
        !world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .any(|record| record.event.edited() == Some(UiPropertyId::TEXT)),
        "the producing frame has left the retained window"
    );
    assert_eq!(
        action.text(),
        Some("typed"),
        "the action owns the bytes it names, so it outlives the frame that \
         produced it"
    );
}

#[test]
fn a_cursor_that_falls_out_of_the_retained_window_reports_the_overrun() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");

    // One action per frame, for longer than the stream retains. The consumer
    // never reads, so its cursor is left behind by retention.
    for _ in 0..=UI_RETAINED_ACTION_FRAMES + 1 {
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
        push_click(&mut world, canvas, go);
    }
    let oldest = world.resource::<acacia_events::EngineEventQueue>().ui_oldest_cursor();
    let oldest_frame = world.resource::<acacia_events::EngineEventQueue>().ui_oldest_frame();
    assert!(oldest > 0, "retention has retired the earliest actions");

    world.swap_events();
    ui_script_action_publish_system(&mut world);

    let overrun = world
        .resource::<UIScriptActionCursor>()
        .overrun()
        .expect("a cursor behind the retained window overran");
    assert_eq!(
        overrun.oldest_available.value(),
        oldest,
        "an overrun says the oldest action the stream can still serve"
    );
    assert_eq!(
        overrun.oldest_frame, oldest_frame,
        "and the frame that produced it, so a host can say what it lost"
    );

    let events = published(&world);
    assert!(
        !events.is_empty(),
        "the read restarts from the oldest retained action rather than \
         answering with nothing"
    );
    assert_eq!(
        events[0].sequence(),
        oldest,
        "and it restarts exactly there"
    );
}

#[test]
fn an_overrun_is_cleared_by_the_next_read_that_keeps_up() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");

    for _ in 0..=UI_RETAINED_ACTION_FRAMES + 1 {
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
        push_click(&mut world, canvas, go);
    }
    world.swap_events();
    ui_script_action_publish_system(&mut world);
    assert!(world.resource::<UIScriptActionCursor>().overrun().is_some());

    early(&mut world);
    assert!(
        world.resource::<UIScriptActionCursor>().overrun().is_none(),
        "an overrun describes the most recent read, not the history of the \
         process"
    );
}

#[test]
fn nothing_is_published_without_a_cursor_to_read_from() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let removed = world.remove_resource::<UIScriptActionCursor>();
    assert!(removed.is_some());

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
    push_click(&mut world, canvas, go);
    world.swap_events();
    ui_script_action_publish_system(&mut world);

    assert!(
        published(&world).is_empty(),
        "the pass reads a cursor before it publishes, so a host that installed \
         none publishes nothing rather than replaying the whole stream"
    );
}
